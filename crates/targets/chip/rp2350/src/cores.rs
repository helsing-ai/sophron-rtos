// @relation(SPH-CHIP-RP2350-014, SPH-CHIP-RP2350-015, SPH-CHIP-RP2350-016, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The decisions of the start of core 1, of its time base and of the doorbell between the cores
//! (SPH-CHIP-RP2350-014, SPH-CHIP-RP2350-015, SPH-CHIP-RP2350-016). The register access is in the
//! target build only.

/// TIMER1_IRQ_0: the interrupt of alarm 0 of TIMER1, the alarm of the kernel of core 1.
pub const CORE1_ALARM_IRQ: u8 = 4;
/// SIO_IRQ_BELL_NS: the interrupt of the Non-secure doorbell of each core (SPH-CHIP-RP2350-015).
pub const DOORBELL_IRQ: u8 = 28;

/// The source number of bit 0 of the doorbell of a core: bit `n` is source `DOORBELL_SOURCE + n`
/// (SPH-CHIP-RP2350-015, SPH-PORT-066). The interrupt lines of the RP2350 end at 51.
pub const DOORBELL_SOURCE: u8 = 64;
/// The number of bits of a doorbell.
pub const DOORBELL_SOURCES: u8 = 8;

/// Gives the doorbell line and the bit of source number `irq`, or `None` for a number that is not a
/// doorbell source (SPH-CHIP-RP2350-015).
pub const fn doorbell_source(irq: u8) -> Option<(u8, u8)> {
    let Some(bit) = irq.checked_sub(DOORBELL_SOURCE) else {
        return None;
    };
    if bit >= DOORBELL_SOURCES {
        return None;
    }
    Some((DOORBELL_IRQ, bit))
}

/// The bound of the steps of the launch sequence. Each step sends one word and reads its echo; a
/// wrong echo starts the sequence again, so the bound permits some restarts of the sequence of six.
pub const LAUNCH_STEPS: u32 = 64;

/// The largest number of microseconds by which the counts of TIMER0 and TIMER1 differ after the copy
/// (SPH-CHIP-RP2350-016): the bound that the chip layer states for the time bases of the two cores
/// (SPH-MC-014). The copy reads TIMER0 and then writes TIMER1, so TIMER1 can miss the ticks of the
/// writes, and the two tick generators can differ by one tick in phase.
/// @relation(SPH-MC-014, SPH-CHIP-RP2350-016, scope=function, role=Implements)
pub const TIME_OFFSET_US: u64 = 2;

/// The bound of the attempts of the copy of the count of TIMER0 into TIMER1.
pub const COPY_ATTEMPTS: u32 = 4;

/// Gives the launch sequence of the boot ROM for core 1: 0, 0, 1, the vector table, the stack
/// pointer and the entry (RP2350 datasheet, section 5.3).
pub const fn launch_words(vector_table: u32, stack: u32, entry: u32) -> [u32; 6] {
    [0, 0, 1, vector_table, stack, entry]
}

/// Gives the next step of the launch sequence after core 1 echoes `received` for `sent` at step
/// `step`: the next word for a correct echo, else the start of the sequence.
pub const fn next_launch_step(step: usize, sent: u32, received: u32) -> usize {
    if received == sent {
        return step.saturating_add(1);
    }
    0
}

/// Tells whether a read `timer1` of TIMER1, between two reads `before` and `after` of TIMER0, is
/// within [`TIME_OFFSET_US`] of the count of TIMER0 at that time (SPH-MC-014).
/// @relation(SPH-MC-014, SPH-CHIP-RP2350-016, scope=function, role=Implements)
pub const fn offsets_agree(before: u64, timer1: u64, after: u64) -> bool {
    before <= after
        && timer1.saturating_add(TIME_OFFSET_US) >= before
        && timer1 <= after.saturating_add(TIME_OFFSET_US)
}

#[cfg(test)]
mod tests;
