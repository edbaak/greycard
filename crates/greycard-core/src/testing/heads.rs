//! The readers of a file's head that this crate keeps to itself, each run
//! over bytes held in memory: what the fuzz targets of them call.

/// A picture's head as a listing reads it: its size, orientation, EXIF,
/// and, of a HEIF, its boxes. Nothing of its picture data is decoded.
pub fn picture(bytes: &[u8]) {
    crate::picture::read_a_head(bytes);
}

/// A TIFF's directories as they are judged before rawler reads them, and
/// walked for where the raw data lies.
pub fn tiff(bytes: &[u8]) {
    use crate::decode::tiff_budget::{judge_bytes, raw_data, slice};
    let _ = judge_bytes(bytes);
    let _ = raw_data(bytes.len() as u64, |at, n| slice(bytes, at, n));
}
