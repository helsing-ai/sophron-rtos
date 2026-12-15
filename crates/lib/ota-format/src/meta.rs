// @relation(SPH-LIB-IMG-004, SPH-LIB-IMG-006, SPH-LIB-IMG-007, SPH-LIB-IMG-008, SPH-LIB-IMG-010, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The image metadata record (SPH-LIB-IMG-004): the identity of an image, which a bootloader, the
//! update receiver and a bench tool read without a run of the image.
//!
//! The record has a fixed layout of little-endian integers and fixed-size fields
//! (SPH-LIB-IMG-006), at [`META_OFFSET`] from the start of the image (SPH-LIB-IMG-007):
//!
//! ```text
//! magic[4] "SPHM" | format[u16] | reserved[u16] | name[32] | board[32] | version[32]
//! | revision[40] | manifest_sha256[32] | security_version[u32]
//! ```
//!
//! A text field holds UTF-8 bytes followed by zero bytes. A field that is full has no zero byte.

/// The offset of the record from the start of the image: after the vector table of the kernel
/// image, which holds at most 240 vectors.
pub const META_OFFSET: usize = 0x400;
/// The magic number at the start of the record.
pub const META_MAGIC: [u8; 4] = *b"SPHM";
/// The format version of the record. It stays 1 until the first release candidate.
pub const META_FORMAT: u16 = 1;
/// The size of the image name field.
pub const NAME_LEN: usize = 32;
/// The size of the board field.
pub const BOARD_LEN: usize = 32;
/// The size of the image version field.
pub const VERSION_LEN: usize = 32;
/// The size of the source revision field: a git commit as 40 hexadecimal digits.
pub const REVISION_LEN: usize = 40;
/// The size of the SHA-256 of the system manifest.
pub const HASH_LEN: usize = 32;
/// The size of the security version (SPH-LIB-IMG-010).
pub const SECURITY_VERSION_LEN: usize = 4;
/// The size of the record.
pub const META_LEN: usize =
    8 + NAME_LEN + BOARD_LEN + VERSION_LEN + REVISION_LEN + HASH_LEN + SECURITY_VERSION_LEN;

/// The fields of a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageMeta<'bytes> {
    /// The image name.
    pub name: &'bytes str,
    /// The board.
    pub board: &'bytes str,
    /// The image version.
    pub version: &'bytes str,
    /// The source revision.
    pub revision: &'bytes str,
    /// The SHA-256 of the system manifest.
    pub manifest_sha256: [u8; HASH_LEN],
    /// The security version: a number that a rollback check compares with a minimum
    /// (SPH-LIB-IMG-010).
    pub security_version: u32,
}

/// Why a record is refused (SPH-LIB-IMG-008).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetaError {
    /// The bytes are shorter than a record.
    Short,
    /// The magic number does not match.
    BadMagic,
    /// The format version is one that this crate does not read.
    UnsupportedFormat(u16),
    /// A text field is not UTF-8, or holds a byte after its first zero byte.
    BadField,
    /// A field to encode is longer than its field.
    FieldTooLong,
}

/// Why an image is refused for installation or start, after its record is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdmitError {
    /// The security version of the image is lower than the minimum (SPH-LIB-IMG-009).
    SecurityVersionTooLow {
        /// The security version of the record.
        found: u32,
        /// The minimum that the caller gave.
        minimum: u32,
    },
    /// The board field of the record is not the board of the caller (SPH-AC-055).
    WrongBoard,
}

/// The field sizes, in the order of the record.
const TEXT_FIELDS: [usize; 4] = [NAME_LEN, BOARD_LEN, VERSION_LEN, REVISION_LEN];

/// Encodes a record (SPH-LIB-IMG-006).
pub fn encode_meta(meta: &ImageMeta<'_>) -> Result<[u8; META_LEN], MetaError> {
    let mut bytes = [0u8; META_LEN];
    bytes[0..4].copy_from_slice(&META_MAGIC);
    bytes[4..6].copy_from_slice(&META_FORMAT.to_le_bytes());
    let texts = [meta.name, meta.board, meta.version, meta.revision];
    let mut at = 8;
    for (text, len) in texts.iter().zip(TEXT_FIELDS) {
        if text.len() > len {
            return Err(MetaError::FieldTooLong);
        }
        bytes[at..at + text.len()].copy_from_slice(text.as_bytes());
        at += len;
    }
    bytes[at..at + HASH_LEN].copy_from_slice(&meta.manifest_sha256);
    at += HASH_LEN;
    bytes[at..at + SECURITY_VERSION_LEN].copy_from_slice(&meta.security_version.to_le_bytes());
    Ok(bytes)
}

/// Decodes a record, and refuses a short record, an unknown format version or a malformed field;
/// it reads no default value in place of a field (SPH-LIB-IMG-008).
pub fn decode_meta(bytes: &[u8]) -> Result<ImageMeta<'_>, MetaError> {
    if bytes.len() < META_LEN {
        return Err(MetaError::Short);
    }
    if bytes[0..4] != META_MAGIC {
        return Err(MetaError::BadMagic);
    }
    let format = u16::from_le_bytes([bytes[4], bytes[5]]);
    if format != META_FORMAT {
        return Err(MetaError::UnsupportedFormat(format));
    }
    let mut texts = [""; 4];
    let mut at = 8;
    for (slot, len) in texts.iter_mut().zip(TEXT_FIELDS) {
        *slot = text_field(&bytes[at..at + len])?;
        at += len;
    }
    let mut manifest_sha256 = [0u8; HASH_LEN];
    manifest_sha256.copy_from_slice(&bytes[at..at + HASH_LEN]);
    at += HASH_LEN;
    let security_version =
        u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let [name, board, version, revision] = texts;
    Ok(ImageMeta {
        name,
        board,
        version,
        revision,
        manifest_sha256,
        security_version,
    })
}

/// Reads a text field: UTF-8 bytes, then only zero bytes.
fn text_field(field: &[u8]) -> Result<&str, MetaError> {
    let end = field
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(field.len());
    if field[end..].iter().any(|byte| *byte != 0) {
        return Err(MetaError::BadField);
    }
    core::str::from_utf8(&field[..end]).map_err(|_| MetaError::BadField)
}

/// Reads the record of an image at [`META_OFFSET`] (SPH-LIB-IMG-007).
pub fn image_meta(image: &[u8]) -> Result<ImageMeta<'_>, MetaError> {
    let Some(bytes) = image.get(META_OFFSET..) else {
        return Err(MetaError::Short);
    };
    decode_meta(bytes)
}

/// Refuses a record whose security version is lower than `minimum`, the lowest version that the
/// caller accepts. The caller reads the record of an image that [`crate::verify_image`] accepted,
/// so that the signature covers the version.
///
/// @relation(SPH-LIB-IMG-009, scope=function)
pub fn check_security_version(meta: &ImageMeta<'_>, minimum: u32) -> Result<(), AdmitError> {
    if meta.security_version < minimum {
        return Err(AdmitError::SecurityVersionTooLow {
            found: meta.security_version,
            minimum,
        });
    }
    Ok(())
}

/// Refuses a record whose board field is not `board`. The comparison is exact: it ignores no case
/// and no prefix, because two boards with one chip differ only in this name. This gives the
/// integrator the check of the installation process and of the boot path.
///
/// @relation(SPH-AC-055, scope=function)
pub fn check_board(meta: &ImageMeta<'_>, board: &str) -> Result<(), AdmitError> {
    if meta.board != board {
        return Err(AdmitError::WrongBoard);
    }
    Ok(())
}

#[cfg(all(test, feature = "sign"))]
mod tests;
