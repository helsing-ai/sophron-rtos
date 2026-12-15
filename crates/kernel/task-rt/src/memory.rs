// @relation(SPH-TGT-010, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The memory set-up of a task image: copy the initialised data, zero the rest (SPH-TGT-010).

/// A memory section of the task, as the linker script gives it: the start and end addresses in
/// RAM, and for initialised data the address of the initial values in flash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    /// The first address of the section in RAM.
    pub start: *mut u32,
    /// The address after the last word of the section in RAM.
    pub end: *mut u32,
    /// The address of the initial values in flash, or null for a zero-initialised section.
    pub load: *const u32,
}

/// The memory of a task that the start code sets up: its initialised data and its zero-initialised
/// data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    /// The initialised data.
    pub data: Section,
    /// The zero-initialised data.
    pub bss: Section,
}

/// Copies the initial values of `data` and zeroes `bss`. Each section lies in the data region of
/// the task, and the linker script aligns each start and end to a word.
pub fn initialise(data: &Section, bss: &Section) {
    let mut target = data.start;
    let mut source = data.load;
    // HA-ALLOW(HA-BOUNDED-LOOP): each iteration moves one word; the loop ends at the section end.
    while target < data.end {
        // SAFETY: the linker script places `.data` in the data region of the task with initial
        // values of the same length in its code region; both are word-aligned and the task has not
        // yet created a reference into them.
        #[allow(unsafe_code)]
        unsafe {
            target.write_volatile(source.read_volatile());
            target = target.add(1);
            source = source.add(1);
        }
    }
    let mut target = bss.start;
    // HA-ALLOW(HA-BOUNDED-LOOP): each iteration zeroes one word; the loop ends at the section end.
    while target < bss.end {
        // SAFETY: the linker script places `.bss` in the data region of the task, word-aligned, and
        // the task has not yet created a reference into it.
        #[allow(unsafe_code)]
        unsafe {
            target.write_volatile(0);
            target = target.add(1);
        }
    }
}
