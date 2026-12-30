//! What a caller asks of a tethered camera, whoever made it.
//!
//! A maker's module knows more than this and may offer more; this is
//! what following a shoot and taking a frame need of each.

use std::io::Write;

use crate::session::Session;
use crate::transport::Transport;
use crate::{Error, Result};

/// Where a frame goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    /// The card. On a Canon or a Nikon the frame is announced and can be
    /// fetched from there, so this both keeps it on the card and brings
    /// it here. A Sony tells nothing of a frame that is on its card
    /// alone.
    Card,
    /// The camera's memory, until we have it. The only copy is ours.
    Host,
    /// The card and the camera's memory.
    Both,
}

/// Whether a release focuses first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Auto,
    /// Shoot as the lens stands.
    Leave,
}

/// A frame the camera told of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub handle: u32,
    /// The card it is on, or none for one in the camera's memory.
    pub storage: Option<u32>,
    pub format: u16,
    /// In bytes, or zero where the camera did not say.
    pub size: u64,
    /// The camera's own text: not a path until [`plain_file_name`] has
    /// passed it. Empty where the camera did not say.
    pub name: String,
}

/// The settings every maker has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Iso,
    Aperture,
    Shutter,
}

/// A setting as it stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub now: Option<String>,
    /// What it may be set to, where the camera lists it.
    pub choices: Vec<String>,
    /// Whether it can be set at all in the camera's mode.
    pub free: bool,
}

/// What a camera told us.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Frame(Frame),
    /// A frame already told of, on the other card.
    Copy(Frame),
    Changed(Setting),
    /// Anything else, in words for a log. Never the camera's own text,
    /// which may name its owner.
    Other(String),
}

/// A camera under control.
pub trait Tether: Sized {
    type Wire: Transport;

    /// Put back what we changed and give the camera its controls back.
    fn finish(self) -> Result<Session<Self::Wire>>;

    /// What is new since the last call. Ask several times a second.
    fn poll(&mut self) -> Result<Vec<News>>;

    /// Shoot one frame. It comes later, from [`Tether::poll`].
    fn shoot(&mut self, focus: Focus) -> Result<()>;

    fn destination(&self) -> Option<Destination>;

    /// Send frames elsewhere. [`Tether::finish`] puts the camera's own
    /// setting back, where it has one.
    fn set_destination(&mut self, to: Destination) -> Result<()>;

    /// Put the camera's own destination back now, and not at the end.
    /// Whether it had been changed. One that fails is tried again by
    /// [`Tether::finish`].
    fn put_back_destination(&mut self) -> Result<bool>;

    /// A setting as last told.
    fn setting(&self, which: Setting) -> Reading;

    /// Set it by its name, such as `400`, `5.6`, or `1/250`.
    fn set(&mut self, which: Setting, name: &str) -> Result<()>;

    /// A setting's value as the camera's own number, for
    /// [`Tether::set_value`]: not every value has a name to set it by.
    fn value(&self, which: Setting) -> Option<i64>;

    /// Set it to a value it had.
    fn set_value(&mut self, which: Setting, value: i64) -> Result<()>;

    /// A frame's name, asked for where the news of it had none.
    fn name(&mut self, frame: &Frame) -> Result<Option<String>>;

    /// Fetch a frame, of `limit` bytes at most. One whose size the
    /// camera does not tell is an error. One from the camera's memory
    /// may come whole at another size than was told, and is kept.
    fn fetch(&mut self, frame: &Frame, limit: u64, sink: &mut dyn Write) -> Result<()>;

    /// Tell the camera a frame from its memory is safe here, once it
    /// is. Nothing is done to a frame on a card.
    fn acknowledge(&mut self, frame: &Frame) -> Result<()>;

    /// The rest of what is known of its state, a line each, for a log.
    /// As in [`News::Other`], never the camera's own text.
    fn report(&self) -> Vec<String>;
}

/// The settings as they were, to be put back.
pub struct Before {
    values: [(Setting, Option<i64>, Option<String>); 3],
    changed: Vec<Setting>,
}

/// What was put back, and what was not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PutBack {
    pub done: Vec<String>,
    pub failed: Vec<String>,
}

impl Before {
    /// How the settings are now.
    pub fn read(camera: &impl Tether) -> Before {
        let values = [Setting::Iso, Setting::Aperture, Setting::Shutter]
            .map(|which| (which, camera.value(which), camera.setting(which).now));
        Before {
            values,
            changed: Vec::new(),
        }
    }

    /// Change a setting, which [`Before::put_back`] will undo. One whose
    /// value could not be read is left alone.
    pub fn set(&mut self, camera: &mut impl Tether, which: Setting, name: &str) -> Result<()> {
        let known = |(of, value, _): &(Setting, Option<i64>, _)| *of == which && value.is_some();
        if !self.values.iter().any(known) {
            return Err(Error::Unsupported(format!(
                "{which:?} to be put back, for it does not tell it; nothing was set"
            )));
        }
        // Noted first: the camera may take it and the answer be lost.
        let first = !self.changed.contains(&which);
        if first {
            self.changed.push(which);
        }
        let done = camera.set(which, name);
        // Refused on our side, so nothing was sent.
        if first && matches!(done, Err(Error::Unsupported(_))) {
            self.changed.pop();
        }
        done
    }

    /// Put the settings we changed back, the last first, and then the
    /// destination. Each is tried.
    pub fn put_back(mut self, camera: &mut impl Tether) -> PutBack {
        let mut out = PutBack::default();
        while let Some(which) = self.changed.pop() {
            for (_, value, name) in self.values.iter().filter(|v| v.0 == which) {
                let name = name.as_deref().unwrap_or("as it was");
                let done = value.map_or(Err(Error::Ignored), |v| camera.set_value(which, v));
                match done {
                    Ok(()) => out.done.push(format!("{which:?} {name}")),
                    Err(e) => out
                        .failed
                        .push(format!("{which:?}, which was {name} ({e})")),
                }
            }
        }
        match camera.put_back_destination() {
            Ok(false) => {}
            Ok(true) => out.done.push("where photos go".into()),
            Err(e) => out.failed.push(format!("where photos go ({e})")),
        }
        out
    }
}

pub(crate) fn no_such(name: &str, which: Setting) -> Error {
    Error::Unsupported(format!("{name} for {which:?}"))
}

/// The camera's name for a file, where it is one we may write under: a
/// stem and an extension of plain letters, and no name that Windows
/// keeps for a device.
pub fn plain_file_name(name: &str) -> Option<&str> {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let ok = |s: &str| (1..=32).contains(&s.len()) && s.chars().all(plain);
    let (stem, extension) = name.split_once('.')?;
    (ok(stem) && ok(extension) && !is_device(stem)).then_some(name)
}

/// CON, NUL, COM1, and their like, which Windows opens as devices
/// whatever extension follows.
fn is_device(stem: &str) -> bool {
    let stem = stem.to_ascii_uppercase();
    let numbered = |of: &str| {
        stem.strip_prefix(of)
            .is_some_and(|n| n.len() == 1 && n.starts_with(|c: char| c.is_ascii_digit()))
    };
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_name_becomes_a_file() {
        for good in ["DSC_0001.NEF", "_DSC0001.ARW", "IMG-1.jpg"] {
            assert_eq!(plain_file_name(good), Some(good));
        }
        for bad in [
            "", ".", "..", "A", "A.", ".NEF", "../A.NEF", "/A.NEF", "a/b.NEF", "a\\b.NEF",
            "C:A.NEF", "A.B.NEF", "A .NEF", "A\0.NEF", "é.NEF", "CON.NEF", "nul.arw", "com1.jpg",
            "LPT9.jpg",
        ] {
            assert_eq!(plain_file_name(bad), None, "{bad:?}");
        }
        assert!(plain_file_name(&format!("{}.NEF", "A".repeat(33))).is_none());
        assert!(plain_file_name("COMB.NEF").is_some());
    }
}
