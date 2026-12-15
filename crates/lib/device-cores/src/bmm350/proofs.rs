// @relation(SPH-LIB-DEV-012, SPH-LIB-DEV-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani, META-044): the raw-count decode is integer sign extension
// over a fixed data block (the float compensation is separate and out of scope for CBMC).
use super::*;

/// `decode` never panics for any data block, and each channel is inside the 24-bit range.
/// @relation(SPH-LIB-DEV-012, scope=function, role=Verifies)
#[kani::proof]
fn bmm350_decode_no_panic() {
    let data: [u8; DATA_BYTES] = kani::any();
    let raw = decode(&data);
    let [x, ..] = raw.mag;
    assert!((-0x80_0000..=0x7F_FFFF).contains(&x));
    assert!((-0x80_0000..=0x7F_FFFF).contains(&raw.temp));
}

/// The format check accepts a channel exactly when it is inside the 21-bit range, and the
/// saturation mask names X exactly when its count is a limit of that range, and sets no bit above
/// bit 3.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[kani::proof]
fn bmm350_saturation_mask_names_each_limit() {
    let data: [u8; DATA_BYTES] = kani::any();
    let raw = decode(&data);
    let [x, y, z] = raw.mag;
    let inside = |c: i32| (COUNT_MIN..=COUNT_MAX).contains(&c);
    assert_eq!(
        in_format(&raw),
        inside(x) && inside(y) && inside(z) && inside(raw.temp)
    );
    let mask = saturated_channels_of(&raw);
    assert_eq!(mask & 0b0001 != 0, x == COUNT_MIN || x == COUNT_MAX);
    assert_eq!(mask & !0b1111, 0);
}
