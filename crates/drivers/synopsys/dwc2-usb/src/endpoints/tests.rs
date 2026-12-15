// @relation(SPH-DRV-DWC2-001, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the plan of the FIFO RAM.
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use super::*;

fn endpoint(max_packet: u16) -> Endpoint {
    Endpoint {
        kind: EndpointType::Bulk,
        max_packet,
    }
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn the_fifos_follow_the_receive_fifo_and_do_not_overlap() {
    let mut inputs = Endpoints::EMPTY;
    inputs.set(0, endpoint(64));
    inputs.set(1, endpoint(64));
    inputs.set(2, endpoint(16));
    let planned = plan(1024, &inputs).expect("the plan fits");
    let (start0, depth0) = planned.tx[0];
    let (start1, depth1) = planned.tx[1];
    let (start2, depth2) = planned.tx[2];
    assert_eq!(
        start0, RX_FIFO_WORDS,
        "the first transmit FIFO follows the receive FIFO"
    );
    assert_eq!(start1, start0 + depth0);
    assert_eq!(start2, start1 + depth1);
    assert!(start2 + depth2 <= 1024, "the plan stays inside the RAM");
    assert!(depth0 >= MIN_TX0_WORDS);
    assert_eq!(
        planned.tx[3],
        (0, 0),
        "an endpoint that is not allocated has no FIFO"
    );
}

/// @relation(SPH-DRV-DWC2-001, scope=function, role=Verifies)
#[test]
fn a_ram_too_small_for_the_endpoints_has_no_plan() {
    let mut inputs = Endpoints::EMPTY;
    for number in 0..8 {
        inputs.set(number, endpoint(64));
    }
    assert!(plan(RX_FIFO_WORDS + 64, &inputs).is_none());
    assert!(plan(RX_FIFO_WORDS - 1, &inputs).is_none());
}
