// @relation(SPH-PORT-042, SPH-TGT-012, SPH-TGT-013, SPH-DRV-EQOS-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register access and the DMA buffer through the handles that the start code gives a task
//! (SPH-PORT-042, SPH-TGT-012, SPH-TGT-013).

use crate::{DmaMemory, Registers};
use hs_sophron_task_rt::{DmaBuffer, Region};

impl Registers for Region {
    fn read(&mut self, offset: u32) -> u32 {
        Region::read(self, offset)
    }

    fn write(&mut self, offset: u32, value: u32) {
        Region::write(self, offset, value);
    }
}

impl DmaMemory for DmaBuffer {
    fn address(&self) -> u32 {
        DmaBuffer::address(self)
    }

    fn len(&self) -> usize {
        DmaBuffer::len(self)
    }

    fn read_word(&mut self, offset: usize) -> Option<u32> {
        DmaBuffer::read_word(self, offset)
    }

    fn write_word(&mut self, offset: usize, value: u32) -> bool {
        DmaBuffer::write_word(self, offset, value)
    }

    fn with_bytes<V, F: FnOnce(&mut [u8]) -> V>(
        &mut self,
        offset: usize,
        len: usize,
        f: F,
    ) -> Result<V, F> {
        let Some(end) = offset.checked_add(len) else {
            return Err(f);
        };
        let Some(bytes) = self.bytes().get_mut(offset..end) else {
            return Err(f);
        };
        Ok(f(bytes))
    }

    fn with_frame<V, F: FnOnce(&[u8]) -> V>(
        &mut self,
        offset: usize,
        len: usize,
        f: F,
    ) -> Result<V, F> {
        let Some(end) = offset.checked_add(len) else {
            return Err(f);
        };
        let Some(bytes) = self.bytes().get(offset..end) else {
            return Err(f);
        };
        Ok(f(bytes))
    }

    fn barrier(&mut self) {
        DmaBuffer::barrier(self);
    }

    fn split_at(self, offset: usize) -> Result<(DmaBuffer, DmaBuffer), DmaBuffer> {
        DmaBuffer::split_at(self, offset)
    }
}
