// @relation(SPH-LIB-IMG-004, SPH-LIB-IMG-006, SPH-LIB-IMG-007, SPH-LIB-IMG-008, SPH-LIB-IMG-010, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

fn sample() -> ImageMeta<'static> {
    ImageMeta {
        name: "demo-nucleo",
        board: "nucleo-h753zi",
        version: "0.1.0",
        revision: "3848aee0000000000000000000000000000000ab",
        manifest_sha256: [7; HASH_LEN],
        security_version: 0x0102_0304,
    }
}

/// @relation(SPH-LIB-IMG-004, SPH-LIB-IMG-006, scope=function, role=Verifies)
#[test]
fn a_record_round_trips_with_each_field() {
    let bytes = encode_meta(&sample()).unwrap();
    assert_eq!(bytes.len(), META_LEN);
    assert_eq!(&bytes[0..4], b"SPHM");
    assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), 1);
    assert_eq!(decode_meta(&bytes), Ok(sample()));
}

/// @relation(SPH-LIB-IMG-010, scope=function, role=Verifies)
#[test]
fn the_security_version_is_a_little_endian_word_after_the_manifest_hash() {
    let bytes = encode_meta(&sample()).unwrap();
    assert_eq!(META_LEN, 180);
    assert_eq!(&bytes[176..180], &[4, 3, 2, 1]);
    for version in [0, 1, u32::MAX] {
        let meta = ImageMeta {
            security_version: version,
            ..sample()
        };
        let encoded = encode_meta(&meta).unwrap();
        assert_eq!(decode_meta(&encoded).unwrap().security_version, version);
    }
}

/// @relation(SPH-LIB-IMG-007, scope=function, role=Verifies)
#[test]
fn the_record_is_at_its_fixed_offset_in_the_image() {
    let mut image = vec![0xFFu8; META_OFFSET];
    image.extend_from_slice(&encode_meta(&sample()).unwrap());
    image.extend_from_slice(&[0xAB; 64]);
    assert_eq!(image_meta(&image), Ok(sample()));
    assert_eq!(
        image_meta(&image[..META_OFFSET + 10]),
        Err(MetaError::Short)
    );
}

/// @relation(SPH-LIB-IMG-008, scope=function, role=Verifies)
#[test]
fn a_short_unknown_or_malformed_record_is_refused() {
    let bytes = encode_meta(&sample()).unwrap();
    assert_eq!(decode_meta(&bytes[..META_LEN - 1]), Err(MetaError::Short));
    let mut magic = bytes;
    magic[0] = b'X';
    assert_eq!(decode_meta(&magic), Err(MetaError::BadMagic));
    let mut format = bytes;
    format[4] = 2;
    assert_eq!(decode_meta(&format), Err(MetaError::UnsupportedFormat(2)));
    let mut gap = bytes;
    gap[8 + 20] = b'x';
    assert_eq!(
        decode_meta(&gap),
        Err(MetaError::BadField),
        "a byte after the zero bytes"
    );
    let mut utf8 = bytes;
    utf8[8] = 0xFF;
    assert_eq!(decode_meta(&utf8), Err(MetaError::BadField));
}

/// @relation(SPH-LIB-IMG-008, scope=function, role=Verifies)
#[test]
fn a_field_longer_than_its_field_is_refused() {
    let long = "x".repeat(NAME_LEN + 1);
    let meta = ImageMeta {
        name: &long,
        ..sample()
    };
    assert_eq!(encode_meta(&meta), Err(MetaError::FieldTooLong));
    let full = "y".repeat(NAME_LEN);
    let meta = ImageMeta {
        name: &full,
        ..sample()
    };
    let bytes = encode_meta(&meta).unwrap();
    assert_eq!(
        decode_meta(&bytes).unwrap().name,
        full,
        "a full field has no zero byte"
    );
}

/// An image whose security version is below the minimum is refused; an equal or higher one is
/// not. A signed image shows that the version is the one that the signature covers.
/// @relation(SPH-LIB-IMG-009, scope=function, role=Verifies)
#[test]
fn an_image_below_the_minimum_security_version_is_refused() {
    let meta = ImageMeta {
        security_version: 5,
        ..sample()
    };
    assert_eq!(check_security_version(&meta, 4), Ok(()));
    assert_eq!(check_security_version(&meta, 5), Ok(()));
    assert_eq!(
        check_security_version(&meta, 6),
        Err(AdmitError::SecurityVersionTooLow {
            found: 5,
            minimum: 6
        })
    );
    assert!(check_security_version(&meta, u32::MAX).is_err());
    let zero = ImageMeta {
        security_version: 0,
        ..sample()
    };
    assert_eq!(check_security_version(&zero, 0), Ok(()));
}

/// The record of a signed image carries the version that the check compares: a change of the
/// version after signing fails the signature, so the check cannot read a forged version.
/// @relation(SPH-LIB-IMG-009, scope=function, role=Verifies)
#[test]
fn the_security_version_of_a_verified_image_is_the_signed_one() {
    use crate::{sign_image, verify_slice};
    use ed25519_dalek::SigningKey;
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let public = key.verifying_key().to_bytes();
    let mut payload = vec![0u8; META_OFFSET];
    payload.extend_from_slice(&encode_meta(&sample()).unwrap());
    let mut image = sign_image(&payload, &key);
    verify_slice(&image, &public).unwrap();
    let meta = image_meta(&image).unwrap();
    assert!(check_security_version(&meta, 0x0102_0304).is_ok());
    assert!(check_security_version(&meta, 0x0102_0305).is_err());
    image[META_OFFSET + 176] = 0xFF;
    assert!(verify_slice(&image, &public).is_err());
}

/// An image for another board is refused, and an image for the board is accepted.
/// @relation(SPH-AC-055, scope=function, role=Verifies)
#[test]
fn an_image_for_another_board_is_refused() {
    let meta = sample();
    assert_eq!(check_board(&meta, "nucleo-h753zi"), Ok(()));
    assert_eq!(
        check_board(&meta, "nucleo-h743zi"),
        Err(AdmitError::WrongBoard)
    );
    assert_eq!(check_board(&meta, ""), Err(AdmitError::WrongBoard));
    assert_eq!(
        check_board(&meta, "nucleo-h753z"),
        Err(AdmitError::WrongBoard)
    );
}
