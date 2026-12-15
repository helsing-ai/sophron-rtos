// @relation(SPH-LIB-DEV-015, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): the resolution of the link ranges over each advertisement
// and each partner word.
use super::*;

/// For each pair of advertisements, the resolved link is an ability of both ends, and no ability
/// of both ends is higher (IEEE 802.3, annex 28B.3).
/// @relation(SPH-LIB-DEV-015, scope=function, role=Verifies)
#[kani::proof]
fn resolve_gives_the_highest_common_ability() {
    let ours = Abilities(kani::any());
    let partner: u16 = kani::any();
    let common = ours.0 & partner;
    match resolve(ours, partner) {
        None => assert_eq!(common & 0x01E0, 0),
        Some(Link {
            fast: true,
            full_duplex: true,
        }) => assert_ne!(common & Abilities::TX100_FULL.0, 0),
        Some(Link {
            fast: true,
            full_duplex: false,
        }) => {
            assert_ne!(common & Abilities::TX100_HALF.0, 0);
            assert_eq!(common & Abilities::TX100_FULL.0, 0);
        }
        Some(Link {
            fast: false,
            full_duplex: true,
        }) => {
            assert_ne!(common & Abilities::T10_FULL.0, 0);
            assert_eq!(common & 0x0180, 0);
        }
        Some(Link {
            fast: false,
            full_duplex: false,
        }) => {
            assert_ne!(common & Abilities::T10_HALF.0, 0);
            assert_eq!(common & 0x01C0, 0);
        }
    }
}
