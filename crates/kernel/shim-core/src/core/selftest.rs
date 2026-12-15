// @relation(SPH-SHIM-060, SPH-SHIM-061, SPH-SHIM-062, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The self-test call in the shim core: one step of the self-test list of the target for each call
//! (SPH-SHIM-060), and the image CRC step, which checks one part of the images for each call
//! (SPH-SHIM-062).

use super::ShimCore;
use crate::steps::{StepKind, step_at};
use crate::target::{Arch, Chip};
use hs_sophron_table::{CRC32C_INIT, RegionEntry, crc32c_finish, crc32c_update};
use hs_sophron_task::{StepResult, TaskIndex};

/// The position of the image CRC step in the images: the image, the bytes of it that the step has
/// read, and the CRC state over them. Image 0 is the image table, image 1 the kernel image, and
/// image `2 + n` the image of task `n`, as the boot check names them (SPH-SHIM-058).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ImageScan {
    image: u16,
    offset: u32,
    state: u32,
}

impl ImageScan {
    /// The position at the start of a cycle: the first byte of the image table.
    pub(super) const START: ImageScan = ImageScan {
        image: 0,
        offset: 0,
        state: CRC32C_INIT,
    };
}

/// One image as the image CRC step reads it: its first address, its length and its CRC in the image
/// table. The image table is read from the bytes of the table, so it has no address.
#[derive(Clone, Copy)]
struct ImageRange {
    start: Option<u32>,
    length: u32,
    crc: u32,
}

/// What one part of the image CRC step found.
struct PartResult {
    /// False when an image whose last part this was differs from the image table.
    passed: bool,
    /// True when the part was the last part of the last image: the cycle of the images is done.
    done: bool,
}

/// The number of the first task image in the images of the scan.
const FIRST_TASK_IMAGE: u16 = 2;

impl<A: Arch, C: Chip> ShimCore<'_, '_, A, C> {
    /// Runs the next step of the self-test list for the running task, whose regions `regions` the
    /// memory protection unit holds, and gives its index and whether it passed (SPH-SHIM-060). A
    /// step passes when it finds no fault and ends within the bound that the target states for it.
    /// The time counts against the budget of the caller, which the kernel core charges with the time
    /// to the next event.
    pub(super) fn run_self_test(&mut self, regions: &[RegionEntry]) -> StepResult {
        let index = self.state.next_step;
        let Some(step) = step_at(A::SELF_TEST_STEPS, C::SELF_TEST_STEPS, index) else {
            self.state.next_step = 0;
            return StepResult {
                step: index,
                passed: false,
            };
        };
        let started = self.chip.now_us();
        let (found_no_fault, advance) = self.run_step(step.kind, regions);
        let elapsed = self.chip.now_us().saturating_sub(started);
        let in_time = elapsed <= u64::from(step.bound_us);
        if advance {
            self.state.next_step =
                next_index(index, A::SELF_TEST_STEPS.len(), C::SELF_TEST_STEPS.len());
        }
        StepResult {
            step: index,
            passed: found_no_fault && in_time,
        }
    }

    /// Runs one step, and gives whether it found no fault, and whether the next call runs the next
    /// step of the list. The image CRC step stays the next step until its parts cover each image
    /// (SPH-SHIM-062).
    fn run_step(&mut self, kind: StepKind, regions: &[RegionEntry]) -> (bool, bool) {
        if let StepKind::ImageCrc { part_bytes } = kind {
            let part = self.crc_part(part_bytes);
            return (part.passed, part.done);
        }
        // The memory protection unit holds the regions of the caller here, because the shim core
        // runs the step after it programs them (SPH-SHIM-061).
        if let StepKind::MpuReadBack = kind {
            return (self.arch.read_back_regions(regions), true);
        }
        if let StepKind::Arch(step) = kind {
            return (self.arch.run_arch_step(step, regions), true);
        }
        let StepKind::Chip(step) = kind else {
            return (false, true);
        };
        (self.chip.run_chip_step(step), true)
    }

    /// Computes the CRC-32C of the next part of at most `part_bytes` bytes of the images, and
    /// compares the CRC of an image with the image table when the part ends it (SPH-SHIM-062). A part
    /// does not cross the end of an image.
    fn crc_part(&mut self, part_bytes: u32) -> PartResult {
        let scan = self.state.scan;
        let Some(image) = self.image_range(scan.image) else {
            self.state.scan = ImageScan::START;
            return PartResult {
                passed: false,
                done: true,
            };
        };
        let take = image.length.saturating_sub(scan.offset).min(part_bytes);
        let Some(state) = self.crc_of_part(&image, scan, take) else {
            self.state.scan = ImageScan::START;
            return PartResult {
                passed: false,
                done: true,
            };
        };
        let offset = scan.offset.saturating_add(take);
        if offset < image.length {
            self.state.scan = ImageScan {
                image: scan.image,
                offset,
                state,
            };
            return PartResult {
                passed: true,
                done: false,
            };
        }
        let passed = crc32c_finish(state) == image.crc;
        let next = scan.image.saturating_add(1);
        let done = next >= self.image_count();
        self.state.scan = ImageScan {
            image: if done { 0 } else { next },
            offset: 0,
            state: CRC32C_INIT,
        };
        PartResult { passed, done }
    }

    /// Gives the CRC state after `take` more bytes of `image` from the position of `scan`.
    fn crc_of_part(&mut self, image: &ImageRange, scan: ImageScan, take: u32) -> Option<u32> {
        let Some(start) = image.start else {
            return self.crc_of_table_part(scan, take);
        };
        self.crc_update_range(scan.state, start.saturating_add(scan.offset), take)
    }

    /// Gives the CRC state after `take` more bytes of the image table from the position of `scan`.
    fn crc_of_table_part(&self, scan: ImageScan, take: u32) -> Option<u32> {
        let Some(table) = self.state.table else {
            return None;
        };
        let (Ok(from), Ok(take)) = (usize::try_from(scan.offset), usize::try_from(take)) else {
            return None;
        };
        let Some(bytes) = table.crc_covered().get(from..from.saturating_add(take)) else {
            return None;
        };
        Some(crc32c_update(scan.state, bytes))
    }

    /// Gives the number of images: the image table, the kernel image and one image for each task.
    fn image_count(&self) -> u16 {
        FIRST_TASK_IMAGE.saturating_add(u16::from(self.task_count()))
    }

    /// Gives image `image` of the scan, or `None` when the image table holds no such image or the
    /// image is empty (SPH-SHIM-058).
    fn image_range(&self, image: u16) -> Option<ImageRange> {
        let Some(table) = self.state.table else {
            return None;
        };
        let range = if image == 0 {
            let (Some(crc), Ok(length)) = (table.crc(), u32::try_from(table.crc_covered().len()))
            else {
                return None;
            };
            ImageRange {
                start: None,
                length,
                crc,
            }
        } else if image == 1 {
            let Some(kernel) = table.kernel_image() else {
                return None;
            };
            ImageRange {
                start: Some(kernel.start),
                length: kernel.length,
                crc: kernel.crc,
            }
        } else {
            return self.task_image_range(image);
        };
        nonempty(range)
    }

    /// Gives the image of the task that image `image` of the scan names, from the base of its code
    /// region (SPH-SHIM-058).
    fn task_image_range(&self, image: u16) -> Option<ImageRange> {
        let (Some(table), Some(task)) = (self.state.table, image.checked_sub(FIRST_TASK_IMAGE))
        else {
            return None;
        };
        let Ok(task) = u8::try_from(task) else {
            return None;
        };
        let Some(record) = table.task_image(task) else {
            return None;
        };
        let (regions, count) = self.regions_of(TaskIndex(task));
        let Some(code) = regions.get(..count).unwrap_or(&[]).first().copied() else {
            return None;
        };
        nonempty(ImageRange {
            start: Some(code.base),
            length: record.length,
            crc: record.crc,
        })
    }
}

/// Gives the image when it holds a byte. An empty image is an image that the build did not seal; the
/// boot check refuses it (SPH-SHIM-058).
fn nonempty(range: ImageRange) -> Option<ImageRange> {
    if range.length == 0 {
        return None;
    }
    Some(range)
}

/// Gives the index of the step after step `index` of a list of the `arch` steps and the `chip`
/// steps, and 0 after the last step of the list.
fn next_index(index: u8, arch: usize, chip: usize) -> u8 {
    let next = usize::from(index).saturating_add(1);
    if next >= arch.saturating_add(chip) {
        return 0;
    }
    u8::try_from(next).unwrap_or(0)
}
