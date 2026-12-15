// @relation(SPH-DRV-STM32L4-050, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the bus of a task. The handles of the tests are never read or written: each test checks
//! only the refusal of the constructor.
#![allow(clippy::expect_used, missing_docs, reason = "test code")]

use hs_sophron_stm32l4_flash::{Clock, Grant, PAGE_BYTES, TaskBus};
use hs_sophron_task_rt::Region;

struct Still;

impl Clock for Still {
    fn now_us(&mut self) -> u64 {
        0
    }
}

const GRANT: Grant = Grant {
    first_page: 18,
    pages: 2,
};

/// A pages region smaller than the grant is refused, so that no write of the driver falls outside
/// the region and is dropped with no error.
///
/// @relation(SPH-DRV-STM32L4-050, scope=function, role=Verifies)
#[test]
fn a_pages_region_smaller_than_the_grant_is_refused() {
    let short = TaskBus::new(
        Region::from_start_code(0x4002_2000, 0x400),
        Region::from_start_code(GRANT.base(), PAGE_BYTES),
        PAGE_BYTES,
        GRANT,
        Still,
    );
    assert!(short.is_none(), "one page for a grant of two");
    let whole = TaskBus::new(
        Region::from_start_code(0x4002_2000, 0x400),
        Region::from_start_code(GRANT.base(), 2 * PAGE_BYTES),
        2 * PAGE_BYTES,
        GRANT,
        Still,
    );
    assert!(whole.is_some(), "a region that holds the grant");
}
