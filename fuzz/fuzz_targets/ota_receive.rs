// @relation(SPH-LIB-IMG-002, SPH-LIB-IMG-003, SPH-PROC-035, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Fuzzes the update image: the image trailer and metadata decoders, and the signature check of a
//! whole image.
//!
//! An update image comes from outside the unit. Each decode must give a value or an error, a forged
//! image must not verify, and no step may panic.
#![no_main]

use ota_format::meta::decode_meta;
use ota_format::{decode_manifest, verify_slice};
use libfuzzer_sys::fuzz_target;

/// A public key that signs no image, so that no fuzzer input can verify.
const KEY: [u8; 32] = [0x5a; 32];

fuzz_target!(|image: &[u8]| {
    let _ = decode_manifest(image);
    let _ = decode_meta(image);
    let _ = verify_slice(image, &KEY);
});
