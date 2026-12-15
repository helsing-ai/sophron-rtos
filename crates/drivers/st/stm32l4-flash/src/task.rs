// @relation(SPH-PORT-042, SPH-DRV-STM32L4-050, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The access through the peripheral handles that the start code of a Sophron task gives
//! (SPH-PORT-042): the flash interface, the granted pages of the flash memory as a second region,
//! and the monotonic time of the task.

use crate::{Bus, Grant};
use hs_sophron_task_rt::Region;

/// The monotonic time of the task, which bounds each wait of the driver.
pub trait Clock {
    /// Reads the monotonic time, in µs.
    fn now_us(&mut self) -> u64;
}

/// The bus of a task that owns the flash interface and the pages of a [`Grant`]. The pages region
/// starts at the first address of the grant and holds the whole grant, so that each address that
/// the driver accepts is inside the region.
pub struct TaskBus<C: Clock> {
    interface: Region,
    pages: Region,
    grant: Grant,
    clock: C,
}

impl<C: Clock> TaskBus<C> {
    /// Joins the handles of the flash interface and of the pages, the size of the pages region in
    /// bytes, the grant of the driver and the clock of the task. Gives `None` when the pages region
    /// does not hold the whole grant, so that no write of the driver falls outside the region
    /// (SPH-DRV-STM32L4-050).
    pub fn new(
        interface: Region,
        pages: Region,
        pages_size: u32,
        grant: Grant,
        clock: C,
    ) -> Option<TaskBus<C>> {
        if pages_size < grant.size() {
            return None;
        }
        Some(TaskBus {
            interface,
            pages,
            grant,
            clock,
        })
    }

    /// The offset of `address` in the pages, or `None` outside the grant.
    fn offset(&self, address: u32) -> Option<u32> {
        let Some(offset) = address.checked_sub(self.grant.base()) else {
            return None;
        };
        if offset >= self.grant.size() {
            return None;
        }
        Some(offset)
    }
}

impl<C: Clock> Bus for TaskBus<C> {
    fn read_register(&mut self, offset: u32) -> u32 {
        self.interface.read(offset)
    }

    fn write_register(&mut self, offset: u32, value: u32) {
        self.interface.write(offset, value);
    }

    fn write_word(&mut self, address: u32, value: u32) -> bool {
        let Some(offset) = self.offset(address) else {
            return false;
        };
        self.pages.write(offset, value);
        true
    }

    fn read_word(&mut self, address: u32) -> u32 {
        let Some(offset) = self.offset(address) else {
            return 0;
        };
        self.pages.read(offset)
    }

    fn now_us(&mut self) -> u64 {
        self.clock.now_us()
    }
}
