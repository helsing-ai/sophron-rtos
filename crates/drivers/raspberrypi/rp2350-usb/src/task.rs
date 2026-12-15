// @relation(SPH-PORT-042, SPH-DRV-RPUSB-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register access through the peripheral handle that the start code gives a task
//! (SPH-PORT-042).

use crate::registers::Registers;
use hs_sophron_task_rt::Region;

impl Registers for Region {
    fn read(&mut self, offset: u32) -> u32 {
        Region::read(self, offset)
    }

    fn write(&mut self, offset: u32, value: u32) {
        Region::write(self, offset, value);
    }
}
