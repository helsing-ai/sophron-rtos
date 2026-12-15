// @relation(SPH-CHIP-S32K3-002, SPH-BLD-040, BOARD-FRDM-S32K3-004, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The image header of the boot ROM of the S32K3 (S32K3 reference manual, section 32.5). The kernel
//! linker script places the section `.sophron.boot_block` at the base of the program flash, where the
//! boot ROM looks first, and the vector table after it (SPH-BLD-040).

/// The marker of a valid image header, at offset 0.
pub const MARKER: u32 = 0x5AA5_5AA5;
/// The boot configuration word: CM7_0_ENABLE (bit 0), and BOOT_SEQ (bit 3) clear for the non-secure
/// boot, in which the boot ROM starts the image with no authentication (section 32.5.1, Table 209).
pub const BOOT_CONFIGURATION: u32 = 1;
/// The value of a word that the header does not use.
pub const UNUSED: u32 = 0xFFFF_FFFF;
/// The number of words of the header after the start address of CM7_0. The header is 256 bytes.
pub const TAIL_WORDS: usize = 60;

/// The image header, with the start address of CM7_0 of type `A`: an address on the host, and a
/// pointer that the linker resolves on the target.
///
/// The header holds no address of a lifecycle configuration word (offset 0x24), because a change of
/// the lifecycle cannot be undone (section 32.5.2), and no start address of another core.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageHeader<A> {
    /// Offset 0x00: [`MARKER`].
    pub marker: u32,
    /// Offset 0x04: [`BOOT_CONFIGURATION`].
    pub boot_configuration: u32,
    /// Offset 0x08: reserved.
    pub reserved: u32,
    /// Offset 0x0C: the vector table of CM7_0.
    pub cm7_0_start: A,
    /// Offsets 0x10 to 0xFC: [`UNUSED`].
    pub tail: [u32; TAIL_WORDS],
}

/// Gives the image header for a vector table of CM7_0 at `vectors`.
pub const fn image_header<A>(vectors: A) -> ImageHeader<A> {
    ImageHeader {
        marker: MARKER,
        boot_configuration: BOOT_CONFIGURATION,
        reserved: UNUSED,
        cm7_0_start: vectors,
        tail: [UNUSED; TAIL_WORDS],
    }
}
