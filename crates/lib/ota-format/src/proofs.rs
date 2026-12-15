// @relation(SPH-LIB-IMG-001, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// `decode_manifest` never panics on any byte buffer and only returns `Some` when the
/// magic matches (it length- and magic-checks before indexing).
#[kani::proof]
fn ota_decode_manifest_no_panic() {
    let bytes: [u8; 16] = kani::any();
    let n: usize = kani::any();
    kani::assume(n <= bytes.len());
    let _ = decode_manifest(&bytes[..n]);
}

/// Encoding a total length then decoding it recovers the length exactly.
#[kani::proof]
fn ota_manifest_roundtrip() {
    let total_len: u32 = kani::any();
    let encoded = encode_manifest(total_len);
    assert_eq!(decode_manifest(&encoded), Some(total_len));
}
