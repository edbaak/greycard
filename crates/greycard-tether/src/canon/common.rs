//! An EOS as any tethered camera.

use std::io::Write;

use super::events::{Event, Object};
use super::exposure::Scale;
use super::{Destination, Eos, Focus, is_frame, property};
use crate::Result;
use crate::session::Session;
use crate::tether::{Frame, News, Reading, Setting, Tether, no_such};
use crate::transport::Transport;

impl From<&Object> for Frame {
    fn from(o: &Object) -> Frame {
        Frame {
            handle: o.handle,
            storage: o.storage,
            format: o.format,
            size: o.size,
            name: o.name.clone(),
        }
    }
}

impl From<&Frame> for Object {
    fn from(f: &Frame) -> Object {
        Object {
            handle: f.handle,
            storage: f.storage,
            format: f.format,
            size: f.size,
            name: f.name.clone(),
            taken: None,
        }
    }
}

fn scale(which: Setting) -> (Scale, u32) {
    match which {
        Setting::Iso => (Scale::Iso, property::ISO),
        Setting::Aperture => (Scale::Aperture, property::APERTURE),
        Setting::Shutter => (Scale::Shutter, property::SHUTTER_SPEED),
    }
}

fn named(scale: Scale, value: u32) -> String {
    scale
        .name(value)
        .map_or_else(|| format!("{value:#x}"), Into::into)
}

/// An event in words. A property's value is shown only where we know
/// it: the owner's name is among the rest.
fn news(event: Event) -> News {
    let object = |what: &str, o: &Object| {
        News::Other(format!(
            "{what} {:08x}, card {:x?}, format {:04x}, {} bytes",
            o.handle, o.storage, o.format, o.size
        ))
    };
    match event {
        Event::Added(o) | Event::Transfer(o) if is_frame(&o) => News::Frame(Frame::from(&o)),
        Event::Added(o) | Event::Transfer(o) => object("a new folder", &o),
        Event::Copy(o) => News::Copy(Frame::from(&o)),
        Event::Changed(o) => object("changed", &o),
        Event::Removed(handle) => News::Other(format!("removed {handle:08x}")),
        Event::Property { property, value } => match property {
            property::ISO => News::Changed(Setting::Iso),
            property::APERTURE => News::Changed(Setting::Aperture),
            property::SHUTTER_SPEED => News::Changed(Setting::Shutter),
            property::DESTINATION | property::AVAILABLE_SHOTS => {
                let number = value.first_chunk().map(|b| u32::from_le_bytes(*b));
                News::Other(format!("property {property:04x} = {number:x?}"))
            }
            _ => News::Other(format!("property {property:04x}, {} bytes", value.len())),
        },
        Event::Options { property, .. } => {
            News::Other(format!("choices for property {property:04x}"))
        }
        Event::Status(status) => News::Other(format!("camera status {status}")),
        Event::WillShutDown => News::Other("the camera will shut down soon".into()),
        Event::Other { code, body } => {
            News::Other(format!("record {code:04x}, {} bytes", body.len()))
        }
    }
}

impl<T: Transport> Tether for Eos<T> {
    type Wire = T;

    fn finish(self) -> Result<Session<T>> {
        Eos::finish(self)
    }

    fn poll(&mut self) -> Result<Vec<News>> {
        Ok(Eos::poll(self)?.into_iter().map(news).collect())
    }

    fn shoot(&mut self, focus: Focus) -> Result<()> {
        Eos::shoot(self, focus)
    }

    fn destination(&self) -> Option<Destination> {
        Eos::destination(self)
    }

    fn set_destination(&mut self, to: Destination) -> Result<()> {
        Eos::set_destination(self, to)
    }

    fn put_back_destination(&mut self) -> Result<bool> {
        Eos::put_back_destination(self)
    }

    fn setting(&self, which: Setting) -> Reading {
        let (scale, code) = scale(which);
        let choices = self.options(code).map_or(&[][..], |o| o.values());
        Reading {
            now: self.number(code).map(|value| named(scale, value)),
            choices: choices.iter().map(|&value| named(scale, value)).collect(),
            free: !choices.is_empty() && !self.picks(code),
        }
    }

    fn set(&mut self, which: Setting, name: &str) -> Result<()> {
        let (scale, code) = scale(which);
        let value = scale.value(name).ok_or_else(|| no_such(name, which))?;
        self.set_number(code, value)
    }

    fn value(&self, which: Setting) -> Option<i64> {
        self.number(scale(which).1).map(i64::from)
    }

    fn set_value(&mut self, which: Setting, value: i64) -> Result<()> {
        let value = u32::try_from(value).map_err(|_| no_such(&value.to_string(), which))?;
        // It had it, so it goes back whether or not it is listed now.
        let code = scale(which).1;
        self.write(code, &value.to_le_bytes())?;
        self.values.insert(code, value.to_le_bytes().to_vec());
        Ok(())
    }

    fn name(&mut self, frame: &Frame) -> Result<Option<String>> {
        Eos::name(self, &frame.into())
    }

    fn fetch(&mut self, frame: &Frame, limit: u64, sink: &mut dyn Write) -> Result<()> {
        Eos::fetch(self, &frame.into(), limit, sink)
    }

    fn acknowledge(&mut self, frame: &Frame) -> Result<()> {
        Eos::acknowledge(self, &frame.into())
    }

    fn report(&self) -> Vec<String> {
        let number = |code| self.number(code);
        let mut lines = vec![
            format!("Exposure mode: {:?}", number(property::EXPOSURE_MODE)),
            format!(
                "Destination value: {:x?} of {:x?}",
                number(property::DESTINATION),
                self.options(property::DESTINATION).map(|o| o.values()),
            ),
            format!("Shots left: {:?}", number(property::AVAILABLE_SHOTS)),
        ];
        for (name, code) in [
            ("Image format", property::IMAGE_FORMAT),
            ("Image format, card 1", property::IMAGE_FORMAT_CARD_1),
            ("Image format, card 2", property::IMAGE_FORMAT_CARD_2),
            ("Image format, computer", property::IMAGE_FORMAT_HOST),
        ] {
            let now = self.image_format(code).map(|f| f.to_string());
            let count = self.options(code).map_or(0, |o| o.formats().len());
            let now = now.as_deref().unwrap_or("not told");
            lines.push(format!("{name}: {now} of {count} choices"));
        }
        lines
    }
}
