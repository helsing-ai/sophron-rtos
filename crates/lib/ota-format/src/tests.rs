// @relation(SPH-LIB-IMG-001, SPH-LIB-IMG-002, SPH-LIB-IMG-003, SPH-LIB-IMG-005, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use ed25519_dalek::SigningKey;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

/// A signed image verifies against the matching public key.
/// @relation(SPH-LIB-IMG-002, SPH-LIB-IMG-003, SPH-AC-049, scope=function, role=Verifies)
#[test]
fn sign_then_verify_ok() {
    let sk = key(7);
    let payload = vec![0xABu8; 1000];
    let image = sign_image(&payload, &sk);
    assert_eq!(image.len(), payload.len() + TRAILER_LEN);
    let meta = verify_slice(&image, sk.verifying_key().as_bytes()).unwrap();
    assert_eq!(meta.img_len, payload.len() as u32);
}

/// Flipping a single payload byte fails the hash check (SPH-LIB-IMG-002).
/// @relation(SPH-LIB-IMG-002, scope=function, role=Verifies)
#[test]
fn tampered_payload_rejected() {
    let sk = key(7);
    let mut image = sign_image(&[0x11u8; 500], &sk);
    image[10] ^= 0xFF;
    assert_eq!(
        verify_slice(&image, sk.verifying_key().as_bytes()),
        Err(VerifyError::HashMismatch)
    );
}

/// A valid image signed by a different key fails signature verification (SPH-LIB-IMG-003).
/// @relation(SPH-LIB-IMG-003, SPH-AC-049, scope=function, role=Verifies)
#[test]
fn wrong_key_rejected() {
    let signer = key(1);
    let attacker_view = key(2);
    let image = sign_image(&[0x22u8; 500], &signer);
    assert_eq!(
        verify_slice(&image, attacker_view.verifying_key().as_bytes()),
        Err(VerifyError::BadSignature)
    );
}

/// Flipping a signature byte fails verification (SPH-LIB-IMG-003).
/// @relation(SPH-LIB-IMG-003, scope=function, role=Verifies)
#[test]
fn tampered_signature_rejected() {
    let sk = key(9);
    let mut image = sign_image(&[0x33u8; 300], &sk);
    let last = image.len() - 1;
    image[last] ^= 0x01;
    assert_eq!(
        verify_slice(&image, sk.verifying_key().as_bytes()),
        Err(VerifyError::BadSignature)
    );
}

/// An image shorter than a trailer is rejected without panicking.
/// @relation(SPH-LIB-IMG-002, scope=function, role=Verifies)
#[test]
fn short_image_rejected() {
    let sk = key(3);
    assert_eq!(
        verify_slice(&[0u8; 10], sk.verifying_key().as_bytes()),
        Err(VerifyError::ShortImage)
    );
}

/// A trailer whose img_len disagrees with the image size is rejected before
/// the hash/signature work (the length-consistency check).
/// @relation(SPH-LIB-IMG-002, scope=function, role=Verifies)
#[test]
fn inconsistent_length_rejected() {
    let sk = key(4);
    let payload_len = 800usize;
    let mut image = sign_image(&[0x44u8; 800], &sk);
    // Corrupt the img_len field (magic stays intact) so it no longer matches
    // total_len - TRAILER_LEN.
    image[payload_len + 8] ^= 0xFF;
    assert_eq!(
        verify_slice(&image, sk.verifying_key().as_bytes()),
        Err(VerifyError::LengthMismatch)
    );
}

/// The payload is hashed in 512-byte chunks, so an image spanning several of them — and ending
/// mid-chunk — has to hash identically to one that fits in a single read. This is the arithmetic
/// that differs between a slice and a real flash device, and the only loop in the verifier.
/// @relation(SPH-LIB-IMG-002, scope=function, role=Verifies)
#[test]
fn a_payload_spanning_several_chunks_verifies() {
    let sk = key(9);
    // Deliberately not a multiple of the chunk size, so the final partial read is exercised.
    let payload: Vec<u8> = (0..2050u32).map(|i| (i % 251) as u8).collect();
    let image = sign_image(&payload, &sk);
    let meta = verify_slice(&image, sk.verifying_key().as_bytes()).unwrap();
    assert_eq!(meta.img_len, 2050);
}

/// Tampering past the first chunk is still caught. A loop that stopped early, or advanced its
/// offset wrongly, would accept an image whose tail nobody hashed — and the tail is where a
/// payload's code lives once the header has been made to look right.
/// @relation(SPH-LIB-IMG-002, scope=function, role=Verifies)
#[test]
fn tampering_beyond_the_first_chunk_is_rejected() {
    let sk = key(9);
    let payload: Vec<u8> = (0..2050u32).map(|i| (i % 251) as u8).collect();
    for at in [513usize, 1024, 2049] {
        let mut image = sign_image(&payload, &sk);
        image[at] ^= 0xFF;
        assert_eq!(
            verify_slice(&image, sk.verifying_key().as_bytes()),
            Err(VerifyError::HashMismatch),
            "a flipped byte at {at} was not caught"
        );
    }
}

/// A trailer that does not start with the magic is refused before anything is hashed, so a slot
/// holding an erased or unrelated image is rejected rather than read as a malformed one.
/// @relation(SPH-LIB-IMG-002, scope=function, role=Verifies)
#[test]
fn a_trailer_without_the_magic_is_rejected() {
    let sk = key(3);
    let mut image = sign_image(&[0x44u8; 600], &sk);
    let magic_at = image.len() - TRAILER_LEN;
    image[magic_at] ^= 0xFF;
    assert_eq!(
        verify_slice(&image, sk.verifying_key().as_bytes()),
        Err(VerifyError::BadMagic)
    );
}

/// A read that fails is a verification failure, not a panic and not an accept. On the device the
/// reader is flash: a bad sector part-way through the payload has to leave the candidate rejected.
/// @relation(SPH-LIB-IMG-002, scope=function, role=Verifies)
#[test]
fn a_failing_read_rejects_rather_than_accepts() {
    let sk = key(5);
    let payload = vec![0x77u8; 1500];
    let image = sign_image(&payload, &sk);
    let pk = *sk.verifying_key().as_bytes();
    let total = image.len() as u32;

    // Failing the trailer read, which is the first thing the verifier does.
    assert_eq!(
        verify_image(total, |_, _| Err(()), &pk),
        Err(VerifyError::Read)
    );

    // Failing part-way through the payload, after the trailer has been accepted.
    let mut seen = 0u32;
    let result = verify_image(
        total,
        |offset, buf| {
            let start = offset as usize;
            if offset < total - TRAILER_LEN as u32 {
                seen += 1;
                if seen > 1 {
                    return Err(());
                }
            }
            buf.copy_from_slice(&image[start..start + buf.len()]);
            Ok(())
        },
        &pk,
    );
    assert_eq!(result, Err(VerifyError::Read));
}

/// A public key that is not a valid curve point is refused rather than panicking inside the
/// signature library. The key is compiled in, so this guards a build mistake, not an attacker.
/// @relation(SPH-LIB-IMG-003, scope=function, role=Verifies)
#[test]
fn a_malformed_public_key_is_rejected() {
    let sk = key(6);
    let image = sign_image(&[0x88u8; 400], &sk);
    assert_eq!(
        verify_slice(&image, &[0xFFu8; 32]),
        Err(VerifyError::BadSignature)
    );
}

/// A reader over a buffer, standing in for the flash the bootloader passes.
fn reader(image: &[u8]) -> impl FnMut(u32, &mut [u8]) -> Result<(), ()> + '_ {
    move |offset, buf| {
        let start = offset as usize;
        let end = start.checked_add(buf.len()).ok_or(())?;
        if end > image.len() {
            return Err(());
        }
        buf.copy_from_slice(&image[start..end]);
        Ok(())
    }
}

/// The promote decision the bootloader makes: a manifest that decodes, describing an image that
/// verifies, is the only combination that promotes.
/// @relation(SPH-LIB-IMG-002, SPH-LIB-IMG-003, scope=function, role=Verifies)
#[test]
fn a_candidate_promotes_only_when_manifest_and_image_both_hold() {
    let sk = key(11);
    let image = sign_image(&[0x5Au8; 1400], &sk);
    let pk = *sk.verifying_key().as_bytes();
    let manifest = encode_manifest(image.len() as u32);

    assert!(candidate_is_valid(
        |b: &mut [u8]| {
            b[..manifest.len()].copy_from_slice(&manifest);
            Ok(())
        },
        reader(&image),
        &pk
    ));
}

/// Every way the decision can go wrong leaves the candidate unpromoted: an unreadable manifest
/// region, an erased or garbage one, a manifest whose length disagrees with the staged image, and
/// an image that does not verify. A slot that fails any of these must not be swapped in — the
/// device would boot it.
/// @relation(SPH-LIB-IMG-002, SPH-LIB-IMG-003, scope=function, role=Verifies)
#[test]
fn a_candidate_is_refused_on_any_failure() {
    let sk = key(11);
    let image = sign_image(&[0x5Au8; 1400], &sk);
    let pk = *sk.verifying_key().as_bytes();
    let good = encode_manifest(image.len() as u32);
    let put = |m: [u8; MANIFEST_WRITE_LEN]| {
        move |b: &mut [u8]| {
            b[..m.len()].copy_from_slice(&m);
            Ok(())
        }
    };

    // The manifest region cannot be read at all.
    assert!(!candidate_is_valid(
        |_: &mut [u8]| Err(()),
        reader(&image),
        &pk
    ));

    // Erased flash: all ones, so no magic.
    assert!(!candidate_is_valid(
        put([0xFFu8; MANIFEST_WRITE_LEN]),
        reader(&image),
        &pk
    ));

    // A manifest claiming more than the slot holds — the read runs off the end.
    assert!(!candidate_is_valid(
        put(encode_manifest(image.len() as u32 + 4096)),
        reader(&image),
        &pk
    ));

    // A well-formed manifest over an image signed by someone else.
    let other = sign_image(&[0x5Au8; 1400], &key(12));
    assert!(!candidate_is_valid(
        put(encode_manifest(other.len() as u32)),
        reader(&other),
        &pk
    ));

    // A well-formed manifest over a tampered image.
    let mut bad = image.clone();
    bad[900] ^= 0xFF;
    assert!(!candidate_is_valid(put(good), reader(&bad), &pk));
}

/// A manifest region shorter than the header is refused before it is indexed. The bootloader
/// hands this a fixed-size buffer, so the guard exists for a caller that does not.
/// @relation(SPH-LIB-IMG-002, scope=function, role=Verifies)
#[test]
fn a_manifest_shorter_than_its_header_is_refused() {
    assert_eq!(decode_manifest(&[]), None);
    assert_eq!(decode_manifest(&MANIFEST_MAGIC), None);
    assert_eq!(decode_manifest(&encode_manifest(4096)[..11]), None);
    // One byte more and the length is readable.
    assert_eq!(decode_manifest(&encode_manifest(4096)[..12]), Some(4096));
}

/// A kernel image with its image metadata record at its fixed offset, signed: the record is in the
/// signed region, so a change to a field of the record makes the check fail.
/// @relation(SPH-LIB-IMG-005, SPH-LIB-IMG-007, scope=function, role=Verifies)
#[test]
fn a_change_to_the_metadata_record_fails_the_signature_check() {
    use crate::meta::{encode_meta, image_meta, ImageMeta, META_OFFSET};
    let sk = key(3);
    let record = encode_meta(&ImageMeta {
        name: "demo-nucleo",
        board: "nucleo-h753zi",
        version: "0.1.0",
        revision: "0123456789abcdef0123456789abcdef01234567",
        manifest_sha256: [1; 32],
        security_version: 3,
    })
    .unwrap();
    let mut payload = vec![0u8; META_OFFSET];
    payload.extend_from_slice(&record);
    payload.extend_from_slice(&[0x5A; 300]);
    let mut image = sign_image(&payload, &sk);
    assert!(verify_slice(&image, sk.verifying_key().as_bytes()).is_ok());
    assert_eq!(image_meta(&image).unwrap().version, "0.1.0");
    image[META_OFFSET + 72] = b'9';
    assert_eq!(image_meta(&image).unwrap().version, "9.1.0");
    assert_eq!(
        verify_slice(&image, sk.verifying_key().as_bytes()),
        Err(VerifyError::HashMismatch),
        "the record is inside the signed payload"
    );
}

/// The order L of the Ed25519 base point, little-endian (RFC 8032 section 5.1).
const GROUP_ORDER: [u8; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
];

/// The encoding of the identity point, which has order 1.
const IDENTITY: [u8; 32] = {
    let mut point = [0u8; 32];
    point[0] = 1;
    point
};

/// Replaces the signature of a signed image with `signature`.
fn with_signature(mut image: Vec<u8>, signature: &[u8; SIGNATURE_LEN]) -> Vec<u8> {
    let start = image.len() - SIGNATURE_LEN;
    image[start..].copy_from_slice(signature);
    image
}

/// S + L is the same scalar modulo L, so a verifier that accepts it accepts a second signature for
/// one image.
/// @relation(SPH-LIB-IMG-012, scope=function, role=Verifies)
#[test]
fn a_signature_with_a_scalar_not_below_the_group_order_is_refused() {
    let sk = key(5);
    let image = sign_image(&[0x44u8; 300], &sk);
    let mut signature: [u8; SIGNATURE_LEN] = image[image.len() - SIGNATURE_LEN..]
        .try_into()
        .expect("64 bytes");
    let mut carry = 0u16;
    for (byte, order) in signature[32..].iter_mut().zip(GROUP_ORDER) {
        let sum = u16::from(*byte) + u16::from(order) + carry;
        *byte = sum as u8;
        carry = sum >> 8;
    }
    assert_eq!(carry, 0, "S + L fits in 256 bits");
    assert_eq!(
        verify_slice(
            &with_signature(image, &signature),
            sk.verifying_key().as_bytes()
        ),
        Err(VerifyError::BadSignature)
    );
}

/// With the identity as the public key and as R, and S = 0, the verification equation holds for
/// each message. Only a check of the order of the points refuses it.
/// @relation(SPH-LIB-IMG-012, scope=function, role=Verifies)
#[test]
fn a_public_key_and_a_signature_of_small_order_are_refused() {
    let image = sign_image(&[0x55u8; 300], &key(6));
    let mut signature = [0u8; SIGNATURE_LEN];
    signature[..32].copy_from_slice(&IDENTITY);
    assert_eq!(
        verify_slice(&with_signature(image, &signature), &IDENTITY),
        Err(VerifyError::BadSignature)
    );
}
