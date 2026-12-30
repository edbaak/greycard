//! What a Nikon says when it is asked for its events.
//!
//! There are two operations for it. The older answers with a count and
//! then a code and one parameter each; the newer with a count, two
//! bytes we know nothing of, and then a code, a number of parameters,
//! and the parameters each.
//!
//! The codes follow libgphoto2's `ptp.h` and the layouts its
//! `ptp-pack.c` (`ptp_unpack_Nikon_EC` and `ptp_unpack_Nikon_EC_EX`)
//! (<https://github.com/gphoto/libgphoto2/tree/master/camlibs/ptp2>),
//! LGPL version 2 or later, copyright 2001-2004 Mariusz Woloszyn,
//! 2003-2020 Marcus Meissner, 2006-2008 Linus Walleij, 2007 Tero
//! Saarni, and 2009-2024 Axel Waggershauser. The code is ours.

use crate::transport::Event;
use crate::wire::{MAX_PARAMS, Params, Reader};
use crate::{Error, Result};

/// Nikon's own events, beside the standard's.
pub mod code {
    /// A frame in the camera's memory.
    pub const ADDED_IN_MEMORY: u16 = 0xC101;
    pub const CAPTURE_COMPLETE_IN_MEMORY: u16 = 0xC102;
}

/// Which of the two layouts an answer has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// GetEvent, 0x90C7.
    Plain,
    /// GetEventEx, 0x941C.
    Extended,
}

/// The events in one answer. One that runs past the end stops the
/// reading, and what came before it stands.
pub fn read(data: &[u8], layout: Layout) -> Vec<Event> {
    let mut events = Vec::new();
    // A camera with nothing to say may send nothing.
    if data.is_empty() {
        return events;
    }
    if let Err(e) = fill(
        &mut Reader::new(data, "list of events"),
        layout,
        &mut events,
    ) {
        log::warn!("{e}, after {} events", events.len());
    }
    events
}

fn fill(r: &mut Reader<'_>, layout: Layout, events: &mut Vec<Event>) -> Result<()> {
    let count = r.u16()?;
    if layout == Layout::Extended && count != 0 {
        r.bytes(2)?;
    }
    for _ in 0..count {
        let code = r.u16()?;
        let params = match layout {
            Layout::Plain => 1,
            Layout::Extended => usize::from(r.u16()?),
        };
        if params > MAX_PARAMS {
            return Err(Error::Malformed("list of events"));
        }
        events.push(Event {
            code,
            transaction: 0,
            params: Params::read(r.bytes(params * 4)?),
        });
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod fixtures {
    pub fn plain(events: &[(u16, u32)]) -> Vec<u8> {
        let mut out = (events.len() as u16).to_le_bytes().to_vec();
        for (code, param) in events {
            out.extend(code.to_le_bytes());
            out.extend(param.to_le_bytes());
        }
        out
    }

    pub fn extended(events: &[(u16, &[u32])]) -> Vec<u8> {
        let mut out = (events.len() as u16).to_le_bytes().to_vec();
        out.extend([0, 0]);
        for (code, params) in events {
            out.extend(code.to_le_bytes());
            out.extend((params.len() as u16).to_le_bytes());
            out.extend(params.iter().flat_map(|p| p.to_le_bytes()));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;
    use crate::wire::noise::feed;

    fn told(events: &[Event]) -> Vec<(u16, &[u32])> {
        events
            .iter()
            .map(|e| (e.code, e.params.as_slice()))
            .collect()
    }

    #[test]
    fn both_layouts_are_read() {
        // By hand, byte for byte.
        let bytes = [2, 0, 0x02, 0x40, 9, 0, 0, 0, 0x01, 0xC1, 1, 0, 0xFF, 0xFF];
        let events = read(&bytes, Layout::Plain);
        assert_eq!(
            told(&events),
            [(0x4002, &[9][..]), (0xC101, &[0xFFFF_0001])]
        );

        let bytes = [2, 0, 0, 0, 0x02, 0x40, 1, 0, 9, 0, 0, 0, 0x0D, 0x40, 0, 0];
        let events = read(&bytes, Layout::Extended);
        assert_eq!(told(&events), [(0x4002, &[9][..]), (0x400D, &[])]);

        assert!(read(&[], Layout::Extended).is_empty());
        assert!(read(&[0, 0], Layout::Extended).is_empty());
    }

    #[test]
    fn a_false_count_or_a_cut_leaves_what_came_whole() {
        let mut plain = plain(&[(0x4002, 1), (0x4002, 2)]);
        plain[0..2].copy_from_slice(&[0xFF, 0xFF]);
        assert_eq!(read(&plain, Layout::Plain).len(), 2);
        assert_eq!(read(&plain[..13], Layout::Plain).len(), 1);

        // Six parameters are more than there can be, though all came.
        let six = extended(&[(0x4002, &[1]), (0xC10B, &[1, 2, 3, 4, 5, 6])]);
        assert_eq!(told(&read(&six, Layout::Extended)), [(0x4002, &[1][..])]);
    }

    #[test]
    fn spoiled_events_are_no_panic_and_no_more_than_came() {
        feed(&plain(&[(0x4002, 1), (0x4006, 0x500F)]), |bytes| {
            assert!(read(bytes, Layout::Plain).len() * 6 <= bytes.len());
        });
        feed(
            &extended(&[(0x4002, &[1]), (0xC10B, &[1, 2]), (0x400D, &[])]),
            |bytes| assert!(read(bytes, Layout::Extended).len() * 4 <= bytes.len()),
        );
    }
}
