//! Whose camera it is.
//!
//! The USB vendor id says who made it, and the device information must
//! not say otherwise. The product id decides nothing: a body we never
//! heard of is tried with what its own list of operations offers.
//!
//! The makers' numbers, and that newer bodies give Microsoft's or MTP's
//! number in place of their own, follow libgphoto2's `ptp.h` and
//! `library.c` (`fixup_cached_deviceinfo`)
//! (<https://github.com/gphoto/libgphoto2/tree/master/camlibs/ptp2>),
//! LGPL version 2 or later, copyright 2001-2005 Mariusz Woloszyn,
//! 2003-2026 Marcus Meissner, 2005 Hubert Figuiere, 2006-2008 Linus
//! Walleij, and 2009-2024 Axel Waggershauser. The code is ours.

use crate::data::DeviceInfo;
use crate::usb;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Maker {
    Canon,
    Fujifilm,
    Nikon,
    Sony,
}

/// Microsoft's number and MTP's, which say nothing of the maker.
const ANYONE: [u32; 3] = [0, 6, 0xFFFF_FFFF];

impl Maker {
    pub fn of_usb(vendor: u16) -> Option<Maker> {
        Some(match vendor {
            usb::CANON => Maker::Canon,
            usb::FUJIFILM => Maker::Fujifilm,
            usb::NIKON => Maker::Nikon,
            usb::SONY => Maker::Sony,
            _ => return None,
        })
    }

    /// The maker by both: none where the vendor id is not one we know,
    /// or the device information names somebody else.
    pub fn of(vendor: u16, info: &DeviceInfo) -> Option<Maker> {
        Maker::of_usb(vendor).filter(|maker| maker.fits(info))
    }

    /// The maker's own vendor extension number.
    fn number(self) -> u32 {
        match self {
            Maker::Canon => 0x0B,
            Maker::Fujifilm => 0x0E,
            Maker::Nikon => 0x0A,
            Maker::Sony => 0x11,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Maker::Canon => "canon",
            Maker::Fujifilm => "fujifilm",
            Maker::Nikon => "nikon",
            Maker::Sony => "sony",
        }
    }

    /// Whether the device information can be this maker's: its number,
    /// or nobody's with its name or none.
    pub fn fits(self, info: &DeviceInfo) -> bool {
        let named = info.manufacturer.to_ascii_lowercase();
        info.vendor_extension == self.number()
            || (ANYONE.contains(&info.vendor_extension)
                && (named.is_empty() || named.contains(self.name())))
    }

    /// The body's name by its product id, where we have a fact for it.
    pub fn known_body(self, product: u16) -> Option<&'static str> {
        match self {
            Maker::Canon => crate::canon::known_body(product),
            Maker::Fujifilm => crate::fuji::known_body(product),
            Maker::Nikon => crate::nikon::known_body(product),
            Maker::Sony => crate::sony::known_body(product),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(number: u32, maker: &str) -> DeviceInfo {
        DeviceInfo {
            vendor_extension: number,
            manufacturer: maker.into(),
            ..DeviceInfo::default()
        }
    }

    #[test]
    fn the_vendor_id_decides_and_the_information_may_object() {
        for (vendor, number, name, is) in [
            (0x04B0, 0x0A, "Nikon Corporation", Some(Maker::Nikon)),
            // As a body that says it is an MTP device.
            (0x04B0, 6, "Nikon Corporation", Some(Maker::Nikon)),
            (0x04B0, 0xFFFF_FFFF, "", Some(Maker::Nikon)),
            (0x054C, 0x11, "Sony Corporation", Some(Maker::Sony)),
            (0x054C, 0xFFFF_FFFF, "Sony Corporation", Some(Maker::Sony)),
            (0x04A9, 0x0B, "Canon.Inc", Some(Maker::Canon)),
            (0x04CB, 6, "FUJIFILM", Some(Maker::Fujifilm)),
            // One maker's vendor id and another's information.
            (0x04B0, 0x11, "Sony Corporation", None),
            (0x054C, 6, "Nikon Corporation", None),
            // A phone.
            (0x18D1, 6, "Google", None),
        ] {
            assert_eq!(
                Maker::of(vendor, &info(number, name)),
                is,
                "{vendor:04x} {number:x} {name}"
            );
        }
    }
}
