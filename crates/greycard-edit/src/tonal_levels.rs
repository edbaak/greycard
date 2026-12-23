//! A Levels channel's mapping, on encoded values before the user curves.
//!
//! The midtone is an input position between the input endpoints, mapped
//! to the middle of the output endpoints. It bends the same monotone
//! spline as Curves; beyond the endpoints its end slopes continue, so
//! output headroom is not discarded merely because an input point moved.

use crate::curve::{MIN_GAP, Spline};
use serde::{Deserialize, Serialize};

/// Global Levels controls, validated when constructed or read.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Points", into = "Points")]
pub struct Levels(pub(crate) Points);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Points {
    #[serde(skip_serializing_if = "is_enabled")]
    pub(crate) enabled: bool,
    pub(crate) input_black: f32,
    pub(crate) input_white: f32,
    pub(crate) midpoint: f32,
    pub(crate) output_black: f32,
    pub(crate) output_white: f32,
    #[serde(skip_serializing_if = "ChannelPoints::is_default")]
    pub(crate) red: ChannelPoints,
    #[serde(skip_serializing_if = "ChannelPoints::is_default")]
    pub(crate) green: ChannelPoints,
    #[serde(skip_serializing_if = "ChannelPoints::is_default")]
    pub(crate) blue: ChannelPoints,
}

impl Default for Points {
    fn default() -> Self {
        Self {
            enabled: true,
            input_black: 0.0,
            input_white: 1.0,
            midpoint: 0.5,
            output_black: 0.0,
            output_white: 1.0,
            red: ChannelPoints::default(),
            green: ChannelPoints::default(),
            blue: ChannelPoints::default(),
        }
    }
}

fn is_enabled(enabled: &bool) -> bool {
    *enabled
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ChannelPoints {
    pub(crate) input_black: f32,
    pub(crate) input_white: f32,
    pub(crate) midpoint: f32,
    pub(crate) output_black: f32,
    pub(crate) output_white: f32,
}

impl Default for ChannelPoints {
    fn default() -> Self {
        Self::from_array([0.0, 1.0, 0.5, 0.0, 1.0])
    }
}

impl ChannelPoints {
    fn from_array(
        [
            input_black,
            input_white,
            midpoint,
            output_black,
            output_white,
        ]: [f32; 5],
    ) -> Self {
        Self {
            input_black,
            input_white,
            midpoint,
            output_black,
            output_white,
        }
    }

    fn array(self) -> [f32; 5] {
        [
            self.input_black,
            self.input_white,
            self.midpoint,
            self.output_black,
            self.output_white,
        ]
    }

    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    fn channel(self) -> Result<ChannelLevels, &'static str> {
        ChannelLevels::new(
            self.input_black,
            self.input_white,
            self.midpoint,
            self.output_black,
            self.output_white,
        )
    }

    fn bake(self) -> Option<BakedLevels> {
        if self.is_default() {
            return None;
        }
        let channel = self.channel().expect("Levels points are validated");
        let t = channel.curve.tangents();
        Some(BakedLevels {
            parameters: [
                [
                    self.input_black,
                    self.input_white,
                    self.midpoint,
                    self.output_black,
                ],
                [self.output_white, t[0], t[1], t[2]],
            ],
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Rgb,
    Red,
    Green,
    Blue,
}

impl Channel {
    pub const ALL: [Self; 4] = [Self::Rgb, Self::Red, Self::Green, Self::Blue];

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "RGB" => Some(Self::Rgb),
            "Red" => Some(Self::Red),
            "Green" => Some(Self::Green),
            "Blue" => Some(Self::Blue),
            _ => None,
        }
    }
}

impl TryFrom<Points> for Levels {
    type Error = &'static str;

    fn try_from(points: Points) -> Result<Self, Self::Error> {
        ChannelLevels::new(
            points.input_black,
            points.input_white,
            points.midpoint,
            points.output_black,
            points.output_white,
        )?;
        points.red.channel()?;
        points.green.channel()?;
        points.blue.channel()?;
        Ok(Self(points))
    }
}

impl From<Levels> for Points {
    fn from(levels: Levels) -> Self {
        levels.0
    }
}

impl Levels {
    pub fn new(points: [f32; 5]) -> Result<Self, &'static str> {
        let [
            input_black,
            input_white,
            midpoint,
            output_black,
            output_white,
        ] = points;
        Points {
            input_black,
            input_white,
            midpoint,
            output_black,
            output_white,
            ..Points::default()
        }
        .try_into()
    }

    /// Combined RGB endpoints from three consecutive 256-bin channel histograms.
    /// Thresholds are hundredths of a percent of pooled channel samples.
    pub fn auto_rgb(bins: &[u32], shadows: u16, highlights: u16) -> Option<[f32; 5]> {
        const BINS: usize = 256;
        if bins.len() != 3 * BINS || shadows > 1000 || highlights > 1000 {
            return None;
        }
        let counts: Vec<u64> = (0..BINS)
            .map(|i| (0..3).map(|c| u64::from(bins[c * BINS + i])).sum())
            .collect();
        let total: u64 = counts.iter().sum();
        if total == 0 {
            return None;
        }
        let quantile = |reverse: bool, threshold: u16| {
            let excluded = total * u64::from(threshold) / 10_000;
            let mut sum = 0;
            (0..BINS).find_map(|i| {
                let index = if reverse { BINS - 1 - i } else { i };
                sum += counts[index];
                (sum > excluded).then_some(index)
            })
        };
        let black = quantile(false, shadows)? as f32 / 255.0;
        let white = quantile(true, highlights)? as f32 / 255.0;
        if white - black < MIN_GAP {
            return None;
        }
        Some([black, white, 0.5, 0.0, 1.0])
    }

    pub fn points(self) -> [f32; 5] {
        let p = self.0;
        [
            p.input_black,
            p.input_white,
            p.midpoint,
            p.output_black,
            p.output_white,
        ]
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn enabled(self) -> bool {
        self.0.enabled
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.0.enabled = enabled;
        self
    }

    pub fn points_for(self, channel: Channel) -> [f32; 5] {
        match channel {
            Channel::Rgb => self.points(),
            Channel::Red => self.0.red.array(),
            Channel::Green => self.0.green.array(),
            Channel::Blue => self.0.blue.array(),
        }
    }

    pub fn with_channel(
        mut self,
        channel: Channel,
        points: [f32; 5],
    ) -> Result<Self, &'static str> {
        let p = ChannelPoints::from_array(points);
        p.channel()?;
        match channel {
            Channel::Rgb => {
                self.0.input_black = p.input_black;
                self.0.input_white = p.input_white;
                self.0.midpoint = p.midpoint;
                self.0.output_black = p.output_black;
                self.0.output_white = p.output_white;
            }
            Channel::Red => self.0.red = p,
            Channel::Green => self.0.green = p,
            Channel::Blue => self.0.blue = p,
        }
        Ok(self)
    }

    pub fn has_color_channels(&self) -> bool {
        !self.0.red.is_default() || !self.0.green.is_default() || !self.0.blue.is_default()
    }

    pub fn channel(self) -> ChannelLevels {
        let p = self.0;
        ChannelLevels::new(
            p.input_black,
            p.input_white,
            p.midpoint,
            p.output_black,
            p.output_white,
        )
        .expect("Levels points are validated when constructed")
    }

    /// Bake once for the CPU and GPU finishes, without sampling a LUT.
    pub fn bake(self) -> Option<BakedChannels> {
        if !self.enabled() || self.is_default() {
            return None;
        }
        Some(BakedChannels {
            channels: [
                ChannelPoints::from_array(self.points()).bake(),
                self.0.red.bake(),
                self.0.green.bake(),
                self.0.blue.bake(),
            ],
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BakedChannels {
    /// Master, red, green and blue, in that order.
    pub channels: [Option<BakedLevels>; 4],
}

impl BakedChannels {
    pub fn at(&self, input: f32, channel: usize) -> f32 {
        let value = self.channels[channel + 1].map_or(input, |own| own.at(input));
        self.master_at(value)
    }

    pub fn master_at(&self, input: f32) -> f32 {
        self.channels[0].map_or(input, |master| master.at(input))
    }
}

/// The spline parameters shared by the CPU and viewport shader.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BakedLevels {
    pub parameters: [[f32; 4]; 2],
}

impl BakedLevels {
    pub fn at(&self, input: f32) -> f32 {
        let [black, white, midpoint, out_black] = self.parameters[0];
        let [out_white, t0, t1, t2] = self.parameters[1];
        let x = (input - black) / (white - black);
        let y = if x < 0.0 {
            x * t0
        } else if x > 1.0 {
            1.0 + (x - 1.0) * t2
        } else {
            let (start, width, y0, y1, m0, m1) = if x < midpoint {
                (0.0, midpoint, 0.0, 0.5, t0, t1)
            } else {
                (midpoint, 1.0 - midpoint, 0.5, 1.0, t1, t2)
            };
            let t = (x - start) / width;
            let t2 = t * t;
            let t3 = t2 * t;
            ((2.0 * t3 - 3.0 * t2 + 1.0) * y0
                + (t3 - 2.0 * t2 + t) * width * m0
                + (-2.0 * t3 + 3.0 * t2) * y1
                + (t3 - t2) * width * m1)
                .clamp(0.0, 1.0)
        };
        out_black + y * (out_white - out_black)
    }
}

/// One channel's Levels mapping, validated and ready to evaluate.
pub struct ChannelLevels {
    input_black: f32,
    input_width: f32,
    output_black: f32,
    output_width: f32,
    curve: Spline,
}

impl ChannelLevels {
    /// Points use the normalized 0–1 scale; `midpoint` is relative to
    /// the two input points, with 0.5 neutral.
    pub fn new(
        input_black: f32,
        input_white: f32,
        midpoint: f32,
        output_black: f32,
        output_white: f32,
    ) -> Result<Self, &'static str> {
        let points = [
            input_black,
            input_white,
            midpoint,
            output_black,
            output_white,
        ];
        if points
            .iter()
            .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
        {
            return Err("Levels points must be finite values between 0 and 1");
        }
        if input_white - input_black < MIN_GAP {
            return Err("Levels input points must be ordered and separated");
        }
        if !(MIN_GAP..=1.0 - MIN_GAP).contains(&midpoint) {
            return Err("Levels midpoint must lie between the input points");
        }
        if output_black > output_white {
            return Err("Levels output points must not be reversed");
        }
        Ok(Self {
            input_black,
            input_width: input_white - input_black,
            output_black,
            output_width: output_white - output_black,
            curve: Spline::new(&[[0.0, 0.0], [midpoint, 0.5], [1.0, 1.0]]),
        })
    }

    /// Map an encoded value without clipping at the input endpoints.
    pub fn at(&self, input: f32) -> Result<f32, &'static str> {
        if !input.is_finite() {
            return Err("Levels input must be finite");
        }
        let t = (input - self.input_black) / self.input_width;
        let output = self.output_black + self.curve.at_extrapolated(t) * self.output_width;
        if !output.is_finite() {
            return Err("Levels output is outside the representable range");
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 1e-4, "{actual} != {expected}");
    }

    #[test]
    fn auto_rgb_uses_both_tails_and_handles_degenerate_histograms() {
        let mut bins = vec![0; 3 * 256];
        assert!(Levels::auto_rgb(&bins, 10, 10).is_none());
        for channel in 0..3 {
            bins[channel * 256 + 5] = 1;
            bins[channel * 256 + 40 + channel * 10] = 1000;
            bins[channel * 256 + 200 + channel * 10] = 1000;
            bins[channel * 256 + 250] = 1;
        }
        let points = Levels::auto_rgb(&bins, 10, 10).unwrap();
        near(points[0], 40.0 / 255.0);
        near(points[1], 220.0 / 255.0);
        assert_eq!(&points[2..], &[0.5, 0.0, 1.0]);
        bins.fill(0);
        bins[100] = 100;
        assert!(Levels::auto_rgb(&bins, 10, 10).is_none());
        assert!(Levels::auto_rgb(&bins[..10], 10, 10).is_none());
    }

    #[test]
    fn auto_rgb_accepts_separate_thresholds_and_rejects_out_of_range() {
        let mut bins = vec![0; 3 * 256];
        bins[5] = 100;
        bins[40] = 900;
        bins[200] = 900;
        bins[250] = 100;
        let none = Levels::auto_rgb(&bins, 0, 0).unwrap();
        near(none[0], 5.0 / 255.0);
        near(none[1], 250.0 / 255.0);
        let asymmetric = Levels::auto_rgb(&bins, 1000, 0).unwrap();
        near(asymmetric[0], 40.0 / 255.0);
        near(asymmetric[1], 250.0 / 255.0);
        let both = Levels::auto_rgb(&bins, 1000, 1000).unwrap();
        near(both[0], 40.0 / 255.0);
        near(both[1], 200.0 / 255.0);
        assert!(Levels::auto_rgb(&bins, 1001, 0).is_none());
        assert!(Levels::auto_rgb(&bins, 0, 1001).is_none());
    }

    #[test]
    fn neutral_is_identity_including_outside_the_display_range() {
        let levels = ChannelLevels::new(0.0, 1.0, 0.5, 0.0, 1.0).unwrap();
        for value in [-0.1, 0.0, 0.25, 0.5, 1.0, 1.2] {
            near(levels.at(value).unwrap(), value);
        }
    }

    #[test]
    fn endpoints_map_without_discarding_available_headroom() {
        let levels = ChannelLevels::new(0.0, 220.0 / 255.0, 0.5, 0.0, 244.0 / 255.0).unwrap();
        near(levels.at(220.0 / 255.0).unwrap() * 255.0, 244.0);
        near(levels.at(225.0 / 255.0).unwrap() * 255.0, 249.54545);
        near(levels.at(230.0 / 255.0).unwrap() * 255.0, 255.09091);

        let lifted = ChannelLevels::new(10.0 / 255.0, 1.0, 0.5, 20.0 / 255.0, 1.0).unwrap();
        assert!(lifted.at(8.0 / 255.0).unwrap() < lifted.at(9.0 / 255.0).unwrap());
        assert!(lifted.at(8.0 / 255.0).unwrap() > 0.0);
    }

    #[test]
    fn midtone_moves_in_the_expected_direction_and_retains_order() {
        for (midpoint, lighter) in [(0.4, true), (0.6, false)] {
            let levels = ChannelLevels::new(0.1, 0.9, midpoint, 0.2, 0.8).unwrap();
            near(levels.at(0.1).unwrap(), 0.2);
            near(levels.at(0.1 + 0.8 * midpoint).unwrap(), 0.5);
            near(levels.at(0.9).unwrap(), 0.8);
            assert_eq!(levels.at(0.5).unwrap() > 0.5, lighter);
            let mut last = levels.at(0.0).unwrap();
            for step in 1..=1000 {
                let value = levels.at(step as f32 / 1000.0).unwrap();
                assert!(value > last, "midpoint {midpoint}, step {step}");
                last = value;
            }
        }
    }

    #[test]
    fn invalid_points_and_nonfinite_pixels_are_reported() {
        assert!(ChannelLevels::new(0.5, 0.5, 0.5, 0.0, 1.0).is_err());
        assert!(ChannelLevels::new(0.0, 1.0, 0.0, 0.0, 1.0).is_err());
        assert!(ChannelLevels::new(0.0, 1.0, 0.5, 1.0, 0.0).is_err());
        assert!(ChannelLevels::new(f32::NAN, 1.0, 0.5, 0.0, 1.0).is_err());
        let levels = ChannelLevels::new(0.0, 1.0, 0.5, 0.0, 1.0).unwrap();
        assert!(levels.at(f32::INFINITY).is_err());
    }

    #[test]
    fn baked_mapping_matches_the_reference_spline() {
        for points in [
            [0.1, 0.9, 0.4, 0.2, 0.8],
            [0.05, 0.95, 0.9, 0.1, 0.98],
            [0.2, 0.8, 0.1, 0.15, 0.9],
        ] {
            let levels = Levels::new(points).unwrap();
            let baked = levels.bake().unwrap();
            let reference = levels.channel();
            for step in 0..=1000 {
                let value = step as f32 / 1000.0;
                near(baked.master_at(value), reference.at(value).unwrap());
            }
        }
        assert!(Levels::default().bake().is_none());
    }

    #[test]
    fn history_treats_the_ordered_points_as_one_setting() {
        let before = crate::Edit {
            tonal_levels: Levels::new([0.1, 0.2, 0.5, 0.0, 1.0]).unwrap(),
            ..Default::default()
        };
        let mut after = before.clone();
        after.tonal_levels = Levels::new([0.8, 0.9, 0.5, 0.0, 1.0]).unwrap();
        let moved = crate::setting::moved(&before, &after);
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].path(), "tonal_levels");
        assert_eq!(
            crate::setting::put_back(&after, &moved, &before),
            Some(before)
        );
    }

    #[test]
    fn sidecar_state_round_trips_and_rejects_reversed_points() {
        let mut edit = crate::Edit::default();
        let default_json = serde_json::to_value(&edit).unwrap();
        assert!(default_json.get("tonal_levels").is_none());
        edit.tonal_levels = Levels::new([0.1, 0.9, 0.4, 0.05, 0.95]).unwrap();
        let mut json = serde_json::to_value(&edit).unwrap();
        let loaded: crate::Edit = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(loaded.tonal_levels, edit.tonal_levels);
        json["tonal_levels"]["input_white"] = 0.05.into();
        assert!(serde_json::from_value::<crate::Edit>(json).is_err());
    }

    #[test]
    fn switch_defaults_on_and_retains_settings_when_off() {
        let old: Levels = serde_json::from_str(r#"{"input_black":0.1}"#).unwrap();
        assert!(old.enabled());
        assert!(serde_json::to_value(old).unwrap().get("enabled").is_none());
        let original = old
            .with_channel(Channel::Red, [0.2, 0.9, 0.4, 0.0, 1.0])
            .unwrap();
        let baked = original.bake().unwrap();
        let disabled = original.with_enabled(false);
        assert!(disabled.bake().is_none());
        let json = serde_json::to_value(disabled).unwrap();
        assert_eq!(json["enabled"], false);
        let restored: Levels = serde_json::from_value(json).unwrap();
        assert_eq!(restored, disabled);
        assert_eq!(restored.with_enabled(true), original);
        assert_eq!(restored.with_enabled(true).bake(), Some(baked));
        assert!(Levels::default().with_enabled(false).bake().is_none());
    }

    #[test]
    fn individual_channels_round_trip_and_precede_the_master() {
        let master = [0.0, 1.0, 0.3, 0.0, 1.0];
        let red = [0.1, 0.9, 0.7, 0.05, 0.95];
        let levels = Levels::new(master)
            .unwrap()
            .with_channel(Channel::Red, red)
            .unwrap();
        let baked = levels.bake().unwrap();
        let x = 0.4;
        let red_curve = ChannelLevels::new(red[0], red[1], red[2], red[3], red[4]).unwrap();
        let master_curve =
            ChannelLevels::new(master[0], master[1], master[2], master[3], master[4]).unwrap();
        near(
            baked.at(x, 0),
            master_curve.at(red_curve.at(x).unwrap()).unwrap(),
        );
        near(baked.at(x, 1), master_curve.at(x).unwrap());
        assert_ne!(
            baked.at(x, 0),
            red_curve.at(master_curve.at(x).unwrap()).unwrap()
        );
        let json = serde_json::to_value(levels).unwrap();
        assert_eq!(
            serde_json::from_value::<Levels>(json.clone()).unwrap(),
            levels
        );
        assert!(json.get("green").is_none());
        let mut bad = json;
        bad["red"]["input_white"] = 0.0.into();
        assert!(serde_json::from_value::<Levels>(bad).is_err());
        let old: Levels = serde_json::from_str(r#"{"input_black":0.1}"#).unwrap();
        assert_eq!(old.points_for(Channel::Green), Levels::default().points());
    }
}
