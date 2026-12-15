// @relation(SPH-LIB-IMG-001, SPH-LIB-IMG-002, SPH-LIB-IMG-003, SPH-LIB-IMG-005, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! OTA image trailer format and verification.
//!
//! An image is signed by appending a fixed [`TRAILER_LEN`]-byte trailer:
//!
//! ```text
//! payload[0..img_len]
//! trailer: magic[8] | img_len[u32 LE] | reserved[u32] | sha256[32] | signature[64]
//! ```
//!
//! The SHA-256 covers the payload (SPH-LIB-IMG-002). The ed25519 signature covers the signed header
//! `magic || img_len || reserved || sha256` (SPH-LIB-IMG-003). The signature covers the header and not
//! the payload, so the signed region is small and the hash still binds the exact payload.
//!
//! # Use
//!
//! - Call [`verify_image`] with the total length of the image and a reader of bytes. It is `no_std`,
//!   does not allocate, and runs the same check against a host buffer in a test and against flash in a
//!   bootloader before the image executes.
//! - Call [`verify_slice`] when the whole image is in a slice.
//! - Record the length of a staged image with [`encode_manifest`], and read it back with
//!   [`decode_manifest`], because the trailer is at the end of the image and the bootloader needs the
//!   length to find it.
//!
//! The crate gives the verification as logic, tested on the host. A bootloader that calls
//! [`verify_image`] before it runs an image gives the execution gate.
//!
//! # Features
//!
//! - `std`: builds with the standard library.
//! - `sign`: host-side image signing with `sign_image`. It enables `std` and needs an allocator for
//!   the assembled image. Verification is always available and `no_std`. The tests run with
//!   `--features sign`.
//!
//! # Example
//!
//! Sign a payload on the host, then verify it as a bootloader does.
//!
//! ```rust
//! # #[cfg(not(feature = "sign"))]
//! # fn main() {}
//! # #[cfg(feature = "sign")]
//! fn main() {
//!     use ed25519_dalek::SigningKey;
//!     use ota_format::{TRAILER_LEN, VerifyError, sign_image, verify_slice};
//!
//!     let key = SigningKey::from_bytes(&[7u8; 32]);
//!     let public = key.verifying_key().to_bytes();
//!
//!     let payload = b"firmware payload";
//!     let image = sign_image(payload, &key);
//!     assert_eq!(image.len(), payload.len() + TRAILER_LEN);
//!
//!     let meta = verify_slice(&image, &public).expect("a signed image verifies");
//!     assert_eq!(usize::try_from(meta.img_len), Ok(payload.len()));
//!
//!     // One changed payload byte fails the hash.
//!     let mut tampered = image.clone();
//!     tampered[0] ^= 1;
//!     assert_eq!(
//!         verify_slice(&tampered, &public).err(),
//!         Some(VerifyError::HashMismatch)
//!     );
//! }
//! ```
//!
//! # Requirements
//!
//! SPH-LIB-IMG-001, SPH-LIB-IMG-002, SPH-LIB-IMG-003 and SPH-LIB-IMG-005.

#![cfg_attr(not(feature = "std"), no_std)]
// Tests are allowed to panic — that is how they report. [lints] has no
// per-target granularity, so the exemption lives here.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

use sha2::{Digest, Sha256};

pub mod meta;

/// Trailer magic identifying the image format/version.
pub const MAGIC: [u8; 8] = *b"SPHOTA01";
/// Bytes of the signed header the ed25519 signature covers: magic + img_len +
/// reserved + sha256.
pub const SIGNED_HEADER_LEN: usize = 8 + 4 + 4 + 32;
/// ed25519 signature length.
pub const SIGNATURE_LEN: usize = 64;
/// Total trailer length appended after the payload.
pub const TRAILER_LEN: usize = SIGNED_HEADER_LEN + SIGNATURE_LEN; // 112

// --- Update manifest (app -> bootloader) ---
//
// The trailer sits at the END of the image, so [`verify_image`] needs the image's
// total length to locate it. The running application knows that length when it
// finishes receiving; the bootloader does not. So after staging an image the app
// records the length in a dedicated flash region (UPDATE_INFO) as this manifest,
// which the bootloader reads before verifying the staged slot (SPH-LIB-IMG-003).

/// Manifest magic (distinct from the image [`MAGIC`]).
pub const MANIFEST_MAGIC: [u8; 8] = *b"SPHUPD01";
/// Manifest write length, padded to a 256-bit flash word (as on the STM32H7) so it is a
/// single aligned flash write: magic (8) + total_len (4) + padding.
pub const MANIFEST_WRITE_LEN: usize = 32;

/// Encode the update manifest: `MANIFEST_MAGIC` then the signed image's total
/// length (payload + trailer) as little-endian `u32`, padded to a flash word.
pub fn encode_manifest(total_len: u32) -> [u8; MANIFEST_WRITE_LEN] {
    let mut m = [0u8; MANIFEST_WRITE_LEN];
    m[0..8].copy_from_slice(&MANIFEST_MAGIC);
    m[8..12].copy_from_slice(&total_len.to_le_bytes());
    m
}

/// Decode an update manifest, returning the staged image's total length, or `None`
/// if the magic does not match (no valid manifest present).
pub fn decode_manifest(bytes: &[u8]) -> Option<u32> {
    if bytes.len() < 12 || bytes[0..8] != MANIFEST_MAGIC {
        return None;
    }
    Some(u32::from_le_bytes([
        bytes[8], bytes[9], bytes[10], bytes[11],
    ]))
}

/// Metadata recovered from a verified image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meta {
    /// Length of the signed payload (excludes the trailer).
    pub img_len: u32,
}

/// Why an image failed verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyError {
    /// The image is smaller than a trailer — nothing valid can be there.
    ShortImage,
    /// A reader call could not supply the requested bytes.
    Read,
    /// The trailer magic did not match.
    BadMagic,
    /// The trailer's img_len is inconsistent with the image size.
    LengthMismatch,
    /// The payload hash did not match the trailer.
    HashMismatch,
    /// The signature did not verify against the trusted key.
    BadSignature,
}

impl core::fmt::Display for VerifyError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let s = match self {
            Self::ShortImage => "image shorter than trailer",
            Self::Read => "reader failed to supply bytes",
            Self::BadMagic => "bad trailer magic",
            Self::LengthMismatch => "img_len inconsistent with image size",
            Self::HashMismatch => "payload hash mismatch",
            Self::BadSignature => "signature verification failed",
        };
        f.write_str(s)
    }
}

impl core::error::Error for VerifyError {}

/// Verify a signed image of `total_len` bytes read through `read`, against the
/// trusted 32-byte ed25519 public key. `read(offset, buf)` must fill `buf`
/// exactly from `offset` (returning `Err(())` if it cannot). The payload is
/// hashed in bounded chunks, so this never allocates and never holds the whole
/// image in memory.
///
/// A boot path that calls this function before it runs an image gives the check of authenticity
/// that SPH-AC-049 requires of the integrator.
///
/// @relation(SPH-AC-049, scope=function)
/// @relation(SPH-LIB-IMG-012, scope=function)
pub fn verify_image<R>(total_len: u32, mut read: R, pubkey: &[u8; 32]) -> Result<Meta, VerifyError>
where
    R: FnMut(u32, &mut [u8]) -> Result<(), ()>,
{
    let total = total_len as usize;
    if total < TRAILER_LEN {
        return Err(VerifyError::ShortImage);
    }

    // The trailer occupies the last TRAILER_LEN bytes; the payload is everything
    // before it.
    let mut trailer = [0u8; TRAILER_LEN];
    read((total - TRAILER_LEN) as u32, &mut trailer).map_err(|_| VerifyError::Read)?;

    if trailer[0..8] != MAGIC {
        return Err(VerifyError::BadMagic);
    }
    let img_len = u32::from_le_bytes([trailer[8], trailer[9], trailer[10], trailer[11]]);
    // The signed payload is exactly the bytes before the trailer.
    if img_len as usize != total - TRAILER_LEN {
        return Err(VerifyError::LengthMismatch);
    }
    let expected_hash = &trailer[16..48];
    let signature = &trailer[SIGNED_HEADER_LEN..TRAILER_LEN];

    // Hash the payload in bounded chunks.
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 512];
    let mut off = 0u32;
    let mut left = img_len as usize;
    while left > 0 {
        let n = left.min(buf.len());
        read(off, &mut buf[..n]).map_err(|_| VerifyError::Read)?;
        hasher.update(&buf[..n]);
        off += n as u32;
        left -= n;
    }
    let digest = hasher.finalize();
    if digest.as_slice() != expected_hash {
        return Err(VerifyError::HashMismatch);
    }

    // Verify the signature over the signed header (magic || img_len || reserved
    // || sha256), i.e. the first SIGNED_HEADER_LEN bytes of the trailer.
    let vk =
        ed25519_dalek::VerifyingKey::from_bytes(pubkey).map_err(|_| VerifyError::BadSignature)?;
    let sig_bytes: [u8; SIGNATURE_LEN] = signature
        .try_into()
        .map_err(|_| VerifyError::BadSignature)?;
    let sig = ed25519_dalek::Signature::from_bytes(&sig_bytes);
    // `verify` accepts a key or an R of small order, so one signature can hold for each image.
    vk.verify_strict(&trailer[..SIGNED_HEADER_LEN], &sig)
        .map_err(|_| VerifyError::BadSignature)?;

    Ok(Meta { img_len })
}

/// Decide whether a staged candidate is fit to promote: the manifest must decode, and the image
/// it describes must verify against the trusted key. Any read failure is a rejection.
///
/// The bootloader holds this decision over flash, which is not something a host test can reach.
/// Taking the two readers as closures is what makes it reachable, and faithfully so: unlike a
/// device on a bus, a byte reader at an offset has no protocol, no timing and no register
/// semantics, so a closure over a buffer is the same thing the bootloader passes rather than a
/// pretend version of it. What is left in the bootloader is the flash wiring.
///
/// @relation(SPH-LIB-IMG-002, scope=function)
/// @relation(SPH-LIB-IMG-003, scope=function)
pub fn candidate_is_valid<M, R>(read_manifest: M, read_image: R, pubkey: &[u8; 32]) -> bool
where
    M: FnOnce(&mut [u8]) -> Result<(), ()>,
    R: FnMut(u32, &mut [u8]) -> Result<(), ()>,
{
    let mut manifest = [0u8; MANIFEST_WRITE_LEN];
    if read_manifest(&mut manifest).is_err() {
        return false;
    }
    let Some(total_len) = decode_manifest(&manifest) else {
        return false;
    };
    verify_image(total_len, read_image, pubkey).is_ok()
}

/// Convenience wrapper: verify a signed image held entirely in `image`.
pub fn verify_slice(image: &[u8], pubkey: &[u8; 32]) -> Result<Meta, VerifyError> {
    verify_image(
        image.len() as u32,
        |offset, buf| {
            let start = offset as usize;
            let end = start + buf.len();
            if end > image.len() {
                return Err(());
            }
            buf.copy_from_slice(&image[start..end]);
            Ok(())
        },
        pubkey,
    )
}

/// Host-side image signing.
#[cfg(feature = "sign")]
mod signing {
    use super::{MAGIC, SIGNED_HEADER_LEN, TRAILER_LEN};
    use ed25519_dalek::{Signer, SigningKey};
    use sha2::{Digest, Sha256};

    /// Append the OTA trailer to `payload`, returning `payload || trailer`. The
    /// resulting image verifies against the signing key's public key via
    /// [`super::verify_slice`].
    pub fn sign_image(payload: &[u8], signing_key: &SigningKey) -> Vec<u8> {
        let mut hasher = Sha256::new();
        hasher.update(payload);
        let digest = hasher.finalize();

        let mut header = [0u8; SIGNED_HEADER_LEN];
        header[0..8].copy_from_slice(&MAGIC);
        header[8..12].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        // reserved [12..16] left zero
        header[16..48].copy_from_slice(&digest);

        let sig = signing_key.sign(&header);

        let mut out = Vec::with_capacity(payload.len() + TRAILER_LEN);
        out.extend_from_slice(payload);
        out.extend_from_slice(&header);
        out.extend_from_slice(&sig.to_bytes());
        out
    }
}

#[cfg(feature = "sign")]
pub use signing::sign_image;

// Bounded model-checking proofs (Kani, HA-PANIC-EVIDENCE): the manifest decoder parses an untrusted
// flash region, so the properties are "never panics on any bytes" and "round-trips".
#[cfg(kani)]
mod proofs;

#[cfg(all(test, feature = "sign"))]
mod tests;
