// @relation(SPH-CHIP-L4-010, SPH-CHIP-L4-036, SPH-CHIP-L4-030, SPH-CHIP-L4-031, SPH-PORT-071, SPH-PORT-075, SPH-PORT-091, SPH-BLD-041, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The facts of a board that the build checks against the chip layer in a constant: the oscillator
//! and the PLL source that it selects (SPH-CHIP-L4-010, SPH-CHIP-L4-036, SPH-BLD-041), the end of the safe state (SPH-BLD-038), the interrupt lines
//! (SPH-BLD-021), and the self-test list of the chip layer (SPH-CHIP-L4-031, SPH-PORT-091).

use crate::clocks::{HSE_HZ, PllSource};
use hs_sophron_shim_core::{AnnexTable, SelfTestStep, StepKind, same_name};

/// The external oscillator of a board that the chip layer serves: the 24 MHz crystal (SPH-CHIP-L4-010).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Oscillator {
    /// The frequency in hertz.
    pub frequency_hz: u32,
}

/// Gives the oscillator of a board declaration, or `None` for each oscillator but a 24 MHz crystal,
/// so that the build of a board with another oscillator stops (SPH-CHIP-L4-010, SPH-BLD-041).
pub const fn oscillator(frequency_hz: u32, mode: &str) -> Option<Oscillator> {
    let crystal = same_name(mode, "crystal");
    if frequency_hz != HSE_HZ || !crystal {
        return None;
    }
    Some(Oscillator { frequency_hz })
}

/// Gives the PLL source of the oscillator of a board: the HSE for the 24 MHz crystal, and the HSI16
/// for a board that states no oscillator (SPH-CHIP-L4-010, SPH-CHIP-L4-036). [`oscillator`] gives no
/// other oscillator, so the build of a board with another one stops before this choice.
pub const fn pll_source(oscillator: Option<Oscillator>) -> PllSource {
    match oscillator {
        Some(_) => PllSource::Hse,
        None => PllSource::Hsi16,
    }
}

/// False: the chip layer does not start the system bootloader of the chip, so a board cannot state it
/// as the end of the safe state of a debug build (SPH-BLD-038). The safe state halts, and the
/// independent watchdog that earlier code started resets the chip (SPH-CHIP-L4-030).
pub const STARTS_ROM_BOOTLOADER: bool = false;

/// A line of a shared interrupt controller. The chip layer gives no line of EXTI to a task: a task
/// polls the pins that it reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterruptLine;

/// Gives the setting of a line of a shared interrupt controller: `None` for each line, so that a
/// manifest that names one does not build (SPH-BLD-021).
pub const fn interrupt_line(
    _controller: &str,
    _port: &str,
    _pin: u8,
    _edge: &str,
    _irq: u8,
) -> Option<InterruptLine> {
    None
}

/// The number of image bytes of one call of the image CRC step (SPH-CHIP-L4-031).
pub const CRC_PART_BYTES: u32 = 1024;

/// The bound of one part of the image CRC step, in microseconds: at 80 MHz the software CRC of 1024
/// bytes at about 12 instructions for each byte takes about 154 µs with no wait state; the bound holds
/// about four times that for the wait states of the flash. It is an estimate, not a measurement
/// (SPH-CHIP-L4-031).
pub const CRC_PART_BOUND_US: u32 = 600;

/// The self-test steps of the chip layer, after the steps of the architecture layer (SPH-CHIP-L4-031).
pub const SELF_TEST_STEPS: [SelfTestStep; 1] = [SelfTestStep {
    kind: StepKind::ImageCrc {
        part_bytes: CRC_PART_BYTES,
    },
    part: "flash: the image table, the kernel image and each task image",
    technique: "CRC-32C, a signature of a double word (IEC 61508-7 A.4.4)",
    table: AnnexTable::A5,
    bound_us: CRC_PART_BOUND_US,
}];

#[cfg(test)]
mod tests;
