// Derived from exfat-slim by David Haig (Apache-2.0); changed by Helsing.

use core::str::EncodeUtf16;

use super::upcase_table::UpcaseTable;

pub(crate) fn read_u16_le<const INDEX: usize, const N: usize>(value: &[u8; N]) -> u16 {
    let mut tmp = [0u8; size_of::<u16>()];
    tmp.copy_from_slice(&value[INDEX..INDEX + size_of::<u16>()]);
    u16::from_le_bytes(tmp)
}

pub(crate) fn read_u32_le<const INDEX: usize, const N: usize>(value: &[u8; N]) -> u32 {
    let mut tmp = [0u8; size_of::<u32>()];
    tmp.copy_from_slice(&value[INDEX..INDEX + size_of::<u32>()]);
    u32::from_le_bytes(tmp)
}

pub(crate) fn read_u64_le<const INDEX: usize, const N: usize>(value: &[u8; N]) -> u64 {
    let mut tmp = [0u8; size_of::<u64>()];
    tmp.copy_from_slice(&value[INDEX..INDEX + size_of::<u64>()]);
    u64::from_le_bytes(tmp)
}

/// calculate the number of 32 byte chunks required for the directory entry set
pub(crate) fn calc_dir_entry_set_len(name_char_count: usize) -> usize {
    // file_dir + stream_extension + file_name entries in blocks of 15 characters
    2 + (name_char_count as u32).div_ceil(15) as usize
}

/// The exFAT name hash: a 16-bit right-rotate folded with each byte of the
/// up-cased name.
///
/// The additions wrap by definition — the hash is a 16-bit accumulator, and the
/// carry out of it is the rotation, not an error. Adding without wrapping is correct only where overflow checks are off,
/// which is correct only where overflow checks are off; this firmware builds with
/// them on, so a plain add would halt on the first file whose name happened to
/// carry (SPH-LIB-EXFAT-005). Reachable from every path that names a file.
pub(crate) fn encode_utf16_upcase_and_hash(s: &str, upcase_table: &UpcaseTable) -> (u16, usize) {
    let mut hash = 0u16;
    let mut count: usize = 0;
    for c in s.encode_utf16() {
        count += 1;
        let c = upcase_table.upcase(c);
        let byte0 = (c & 0xFF) as u8;
        let byte1 = (c >> 8) as u8;
        for byte in [byte0, byte1] {
            let carry: u16 = if hash & 1 > 0 { 0x8000 } else { 0 };
            hash = carry
                .wrapping_add(hash.wrapping_shr(1))
                .wrapping_add(byte as u16);
        }
    }

    (hash, count)
}

// The split index comes from rfind on this same string, so both halves are on a
// character boundary by construction.
#[allow(clippy::string_slice)]
pub(crate) fn split_path(path: &str) -> (&str, &str) {
    // `rsplit_once` gives both halves without an index into the string, so a path that a caller
    // builds from untrusted bytes cannot reach the panic of a slice that is not on a character
    // boundary (SPH-LIB-EXFAT-002).
    match path.rsplit_once(['/', '\\']) {
        Some((directory, name)) => (directory.trim(), name.trim()),
        None => ("", path.trim()),
    }
}

pub(crate) struct Utf16Chunks<'a> {
    iter: EncodeUtf16<'a>,
}

impl<'a> Utf16Chunks<'a> {
    pub fn new(s: &'a str) -> Self {
        let iter = s.encode_utf16();
        Self { iter }
    }

    /// Fill `chunk` with the next `N` code units of the name, or `None` once the
    /// name is exhausted.
    ///
    /// Drawing from the iterator until it is empty and returning `None` the
    /// moment the chunk is full — dropping the code unit it had just taken and
    /// telling the caller the name is over. A name longer than one chunk therefore
    /// writes *no* name entries at all: the directory entry set claims the entries
    /// its length needs, the checksum is computed over the two that were written,
    /// and the file is unfindable in a directory that no longer validates. Fifteen
    /// units is one entry, so every name of sixteen characters or more is affected
    /// — a length nothing stops a configuration file from having.
    pub fn next_chunk<const N: usize>(&mut self, chunk: &mut [u16; N]) -> Option<usize> {
        let mut index = 0;
        while index < N {
            match self.iter.next() {
                Some(item) => {
                    chunk[index] = item;
                    index += 1;
                }
                None => break,
            }
        }

        if index == 0 {
            None
        } else {
            chunk[index..].fill(0);
            Some(index)
        }
    }
}

#[allow(unused)]
#[cfg(test)]
mod tests;
