// @relation(SPH-PORT-091, SPH-SHIM-060, SPH-SHIM-061, SPH-SHIM-062, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The self-test list of a target: each step, the part that it tests, its technique, the table of
//! IEC 61508-2 Annex A that gives the technique, and the bound on its time (SPH-PORT-091). The chip
//! layer states the list as a constant of its [`crate::Chip`] implementation; the shim core runs
//! one step for each self-test call (SPH-SHIM-060).

/// The largest number of steps in a self-test list: the call gives the index of a step in one byte.
pub const MAX_STEPS: usize = 256;

/// The number of bytes that the image CRC step reads at one time, as the boot check does
/// (SPH-SHIM-058). The part size of the step is a multiple of it.
pub const CRC_CHUNK_BYTES: u32 = 64;

/// The table of IEC 61508-2:2010 Annex A that gives the diagnostic technique of a step, and with it
/// the maximum diagnostic coverage that the integrator can claim (SPH-PORT-091).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnnexTable {
    /// Table A.4, processing units.
    A4,
    /// Table A.5, invariable memory ranges.
    A5,
    /// Table A.6, variable memory ranges.
    A6,
    /// Table A.8, data paths (internal communication). Table A.1 names it for the memory management
    /// unit.
    A8,
    /// Table A.11, clock.
    A11,
}

/// What a step does, and the layer that runs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    /// The shim core computes the CRC-32C of the next `part_bytes` bytes of the images, and compares
    /// the CRC of an image with the image table when its last part is done (SPH-SHIM-062). The step
    /// stays the next step of the list until the parts cover each image, so that one cycle of the
    /// list covers each image. A chip layer states it, because the time of a part depends on the
    /// flash and the clock of the chip.
    ImageCrc {
        /// The largest number of bytes of one part: a multiple of [`CRC_CHUNK_BYTES`], not zero.
        part_bytes: u32,
    },
    /// The shim core reads each region register of the memory protection unit with
    /// `Arch::read_back_regions`, and compares it with the region plan of the calling task
    /// (SPH-SHIM-061). The architecture layer states it, because the time of the read depends on
    /// the number of its region slots.
    MpuReadBack,
    /// The architecture layer runs its own step with this index (`Arch::run_arch_step`), with the
    /// region plan of the calling task.
    Arch(u8),
    /// The chip layer runs its own step with this index (`Chip::run_chip_step`).
    Chip(u8),
}

/// One step of the self-test list of a target (SPH-PORT-091).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelfTestStep {
    /// What the step does.
    pub kind: StepKind,
    /// The part of the hardware that the step tests.
    pub part: &'static str,
    /// The diagnostic technique, with its reference in IEC 61508-7.
    pub technique: &'static str,
    /// The table of IEC 61508-2 Annex A that gives the technique.
    pub table: AnnexTable,
    /// The bound on the time of one call of the step, in microseconds. A step that takes longer
    /// fails (SPH-SHIM-060).
    pub bound_us: u32,
}

impl SelfTestStep {
    /// Tells whether the step states each fact of SPH-PORT-091: a part, a technique and a bound
    /// that are not empty, and for the image CRC step a part size that is a multiple of
    /// [`CRC_CHUNK_BYTES`] and not zero.
    pub const fn is_complete(&self) -> bool {
        let stated = !self.part.is_empty() && !self.technique.is_empty() && self.bound_us > 0;
        let StepKind::ImageCrc { part_bytes } = self.kind else {
            return stated;
        };
        let whole_chunks = part_bytes.checked_rem(CRC_CHUNK_BYTES);
        let sized = part_bytes > 0 && matches_zero(whole_chunks);
        stated && sized
    }
}

/// Tells whether a remainder is `Some(0)`, as a `const fn` with no pattern of more than one
/// condition.
const fn matches_zero(remainder: Option<u32>) -> bool {
    let Some(value) = remainder else {
        return false;
    };
    value == 0
}

/// Tells whether the self-test list of a target obeys SPH-PORT-091 and SPH-SHIM-062. The list is
/// the steps of the architecture layer, then the steps of the chip layer. It holds one step or more
/// and at most [`MAX_STEPS`], and each step is complete. The architecture layer states only steps of
/// the kind [`StepKind::Arch`]. The chip layer states only steps of the kind [`StepKind::Chip`] and
/// exactly one image CRC step.
pub const fn lists_are_valid(arch: &[SelfTestStep], chip: &[SelfTestStep]) -> bool {
    let total = arch.len().saturating_add(chip.len());
    let sized = total <= MAX_STEPS;
    sized && arch_steps_are_valid(arch) && chip_steps_are_valid(chip)
}

/// Tells whether the steps of an architecture layer obey SPH-PORT-091: each step is complete and of
/// the kind [`StepKind::Arch`] or [`StepKind::MpuReadBack`]. An architecture layer can state no step.
pub const fn arch_steps_are_valid(steps: &[SelfTestStep]) -> bool {
    steps_obey(steps, true)
}

/// Tells whether the steps of a chip layer obey SPH-PORT-091 and SPH-SHIM-062: each step is complete
/// and not a step of the architecture layer, and exactly one step is the image CRC step.
pub const fn chip_steps_are_valid(steps: &[SelfTestStep]) -> bool {
    steps_obey(steps, false) && crc_steps_in(steps) == 1
}

/// Tells whether each step is complete and of a kind that its layer runs: [`StepKind::Arch`] for
/// the architecture layer, and the other kinds for the chip layer.
const fn steps_obey(steps: &[SelfTestStep], arch_layer: bool) -> bool {
    let mut rest = steps;
    // HA-ALLOW(HA-BOUNDED-LOOP): no `for` loop in a `const fn`; each pass takes one step of the list.
    while let Some((step, tail)) = rest.split_first() {
        let of_arch = is_arch_step(step.kind);
        if !step.is_complete() || of_arch != arch_layer {
            return false;
        }
        rest = tail;
    }
    true
}

/// Gives the number of image CRC steps of a list.
const fn crc_steps_in(steps: &[SelfTestStep]) -> usize {
    let mut count = 0usize;
    let mut rest = steps;
    // HA-ALLOW(HA-BOUNDED-LOOP): no `for` loop in a `const fn`; each pass takes one step of the list.
    while let Some((step, tail)) = rest.split_first() {
        if let StepKind::ImageCrc { .. } = step.kind {
            count = count.saturating_add(1);
        }
        rest = tail;
    }
    count
}

/// Tells whether a step is a step that the architecture layer states: [`StepKind::Arch`] or
/// [`StepKind::MpuReadBack`].
const fn is_arch_step(kind: StepKind) -> bool {
    if let StepKind::MpuReadBack = kind {
        return true;
    }
    let StepKind::Arch(_) = kind else {
        return false;
    };
    true
}

/// Gives step `index` of the self-test list: the steps of the architecture layer, then the steps of
/// the chip layer. Gives `None` past the end of the list.
pub fn step_at(arch: &[SelfTestStep], chip: &[SelfTestStep], index: u8) -> Option<SelfTestStep> {
    let index = usize::from(index);
    if let Some(step) = arch.get(index) {
        return Some(*step);
    }
    let Some(in_chip) = index.checked_sub(arch.len()) else {
        return None;
    };
    let Some(step) = chip.get(in_chip) else {
        return None;
    };
    Some(*step)
}

#[cfg(test)]
mod tests;
