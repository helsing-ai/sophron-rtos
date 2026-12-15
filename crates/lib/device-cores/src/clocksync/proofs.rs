// @relation(SPH-LIB-DEV-009, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// Applying the map never panics, whatever the anchor, rate and timestamp.
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[kani::proof]
fn clocksync_map_no_panic() {
    let snap = Snapshot {
        synced: kani::any(),
        anchor_local_us: kani::any(),
        anchor_companion_us: kani::any(),
        rate_ppb: kani::any(),
    };
    let _ = snap.at(kani::any());
}

/// Folding an arbitrary companion timestamp never panics.
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(3)]
fn clocksync_observe_no_panic() {
    let mut c = ClockSync::new(Config::COMPANION);
    let _ = c.observe(kani::any(), kani::any());
    let _ = c.observe(kani::any(), kani::any());
}

/// The same, at the inertial preset. A separate harness because the bounds are
/// the arithmetic: this config's rate, drift and slew ceilings are two orders
/// above the companion's, and they multiply elapsed time in the envelope, the
/// slew allowance and the fit clamp. Panic-freedom at one set of magnitudes is
/// not panic-freedom at the other.
///
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(3)]
fn clocksync_inertial_observe_no_panic() {
    let mut c = ClockSync::new(Config::INERTIAL);
    let _ = c.observe(kani::any(), kani::any());
    let _ = c.observe(kani::any(), kani::any());
}
