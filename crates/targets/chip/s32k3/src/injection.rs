// @relation(SPH-CHIP-S32K3-034, SPH-CHIP-S32K3-035, SPH-CHIP-S32K3-036, SPH-CHIP-S32K3-038, SPH-CHIP-S32K3-044, SPH-CHIP-S32K3-030, SPH-PORT-113, SPH-PORT-086, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The start-up tests of the hardware safety mechanisms of the S32K358 through the EIM (S32K3
//! reference manual, chapter 50; SPH-PORT-113): the lockstep comparator (SPH-CHIP-S32K3-034), the ECC
//! of the SRAM (SPH-CHIP-S32K3-035) and the ECC of the TCM of CM7_0 (SPH-CHIP-S32K3-036), and the test
//! of the software notification (SPH-CHIP-S32K3-044). The values and the decisions are here, so that
//! a host test runs each test against a model of a mechanism with each fault; the register access is
//! in the target build.
//!
//! An EIM channel inverts the bits that its descriptor words select in each read of its memory, or
//! in the inputs of its comparator, while the channel and GEIEN are both enabled (section 50.4). A
//! write of a descriptor word disables the channel, so the descriptor comes first.

use crate::faults::NCF_SOFTWARE;

/// The base of EIM_0 and of EIM_2 on the S32K358 (Table 273, section 50.8).
pub const EIM_0: usize = 0x4050_C000;
/// EIM_2.
pub const EIM_2: usize = 0x4051_4000;
/// EIMCR and EICHEN (sections 50.6.2 and 50.6.3).
pub const EIMCR: usize = 0x0;
/// EICHEN.
pub const EICHEN: usize = 0x4;
/// EIMCR.GEIEN (bit 0): the global enable of the injection.
pub const EIMCR_GEIEN: u32 = 1;

/// Gives the bit of EICHEN that enables channel `channel`: EICHnEN is bit 31 minus n (section
/// 50.6.3). Gives zero for a channel above 31.
pub fn channel_enable(channel: u8) -> u32 {
    let Some(bit) = 31_u32.checked_sub(u32::from(channel)) else {
        return 0;
    };
    1_u32.checked_shl(bit).unwrap_or(0)
}

/// Gives the offset of word `word` of the descriptor of channel `channel`: 0x100, plus 0x40 for each
/// channel, plus 4 for each word (section 50.6.1). Gives `None` for a channel above 31 or a word above
/// 15.
pub fn descriptor_offset(channel: u8, word: u8) -> Option<usize> {
    if channel > 31 || word > 15 {
        return None;
    }
    // The bounds above keep each product and the sum far below the maximum of `usize`.
    let channel_part = usize::from(channel).saturating_mul(0x40);
    let word_part = usize::from(word).saturating_mul(4);
    Some(
        0x100_usize
            .saturating_add(channel_part)
            .saturating_add(word_part),
    )
}

/// The FCCU channel of the lockstep pair, of the interconnect, of the ECC of the RAM, the TCM and the
/// caches, and of the flash (Table 296).
pub const NCF_LOCKSTEP: u32 = 0;
/// NCF\[1\], the interconnect.
pub const NCF_INTERCONNECT: u32 = 1;
/// NCF\[2\], the ECC of the RAM, the TCM and the caches.
pub const NCF_RAM: u32 = 2;
/// NCF\[3\], the flash.
pub const NCF_FLASH: u32 = 3;

/// The channel of EIM_0 that injects into the lockstep comparator, and the descriptor word that holds
/// the error injection bits 29:0 of the comparator (Table 275).
pub const LOCKSTEP_CHANNEL: u8 = 16;
/// The descriptor word of [`LOCKSTEP_CHANNEL`].
pub const LOCKSTEP_WORD: u8 = 1;
/// One inverted input of the comparator: bit 0 of the error injection bits.
pub const LOCKSTEP_MASK: u32 = 1;

/// The value that an ECC test writes into its test word: each byte differs, and the word has as many
/// ones as zeros.
pub const TEST_PATTERN: u32 = 0xA5C3_5A3C;
/// A data mask of one inverted bit, which the ECC corrects.
pub const SINGLE_BIT: u32 = 1;
/// A data mask of two inverted bits, which the ECC detects and does not correct. An inversion of more
/// than two bits is not defined (section 50.4).
pub const DOUBLE_BIT: u32 = 0b11;

/// One ECC under test: its EIM channel, the descriptor word that holds bits 31:0 of its read data,
/// its ERM channel, and the address of its test word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EccTarget {
    /// The base of the EIM of the channel.
    pub eim: usize,
    /// The EIM channel.
    pub channel: u8,
    /// The descriptor word of bits 31:0 of the read data: word 2 for a memory with 64 data bits,
    /// word 1 for a memory with 32 data bits (Tables 275 and 277).
    pub data_word: u8,
    /// The index of the ERM, 0 or 1.
    pub erm: usize,
    /// The channel of the memory in that ERM (Tables 292 and 294).
    pub erm_channel: u8,
    /// The address of the test word: a word that holds no value that a part of the system uses
    /// during the test, 8-byte aligned for a memory with 64 data bits.
    pub test_word: u32,
    /// The value of the test word during the test.
    pub pattern: u32,
    /// True when the test writes [`EccTarget::pattern`] into the test word before the test and zero
    /// after it. False when the test word already holds the pattern and takes no store of the test.
    pub writes: bool,
}

/// The ECC of SRAM0, SRAM1 and SRAM2: EIM_2 channels 0 to 2, 64 data bits (Table 277), and ERM_0
/// channels 0 and 1 and ERM_1 channel 0 (Tables 292 and 294). The test word is the first double word
/// of each SRAM, which holds zero after the start-up RAM test (SPH-PORT-085); the test writes zero to
/// it again at its end, so that no task finds its value (SPH-PORT-086).
pub const SRAM_TARGETS: [EccTarget; 3] = [
    EccTarget {
        eim: EIM_2,
        channel: 0,
        data_word: 2,
        erm: 0,
        erm_channel: 0,
        test_word: 0x2040_0000,
        pattern: TEST_PATTERN,
        writes: true,
    },
    EccTarget {
        eim: EIM_2,
        channel: 1,
        data_word: 2,
        erm: 0,
        erm_channel: 1,
        test_word: 0x2044_0000,
        pattern: TEST_PATTERN,
        writes: true,
    },
    EccTarget {
        eim: EIM_2,
        channel: 2,
        data_word: 2,
        erm: 1,
        erm_channel: 0,
        test_word: 0x2048_0000,
        pattern: TEST_PATTERN,
        writes: true,
    },
];

/// The ECC of the ITCM of CM7_0: EIM_0 channel 10, 64 data bits (Table 275), and ERM_0 channel 10.
/// The image places nothing in the ITCM, so its last double word is the test word. Only a 64-bit
/// store of the core writes a word of the ITCM with a valid ECC code (section 3.5), so the test
/// writes nothing: the test word keeps the zero that the memory preparation wrote with such stores
/// (SPH-CHIP-S32K3-030).
pub const ITCM_TARGET: EccTarget = EccTarget {
    eim: EIM_0,
    channel: 10,
    data_word: 2,
    erm: 0,
    erm_channel: 10,
    test_word: 0x0000_FFF8,
    pattern: 0,
    writes: false,
};

/// Gives the ECC targets of the D0TCM and the D1TCM of CM7_0, from the address of a pair of test words
/// that the kernel reserves, 8-byte aligned: EIM_0 channels 11 and 12, 32 data bits (Table 275), and
/// ERM_0 channels 11 and 12. The D0TCM holds the words whose address bit 2 is zero, and the D1TCM the
/// others, so the first word of the pair is in the D0TCM and the second in the D1TCM.
pub const fn dtcm_targets(pair: u32) -> [EccTarget; 2] {
    [
        EccTarget {
            eim: EIM_0,
            channel: 11,
            data_word: 1,
            erm: 0,
            erm_channel: 11,
            test_word: pair,
            pattern: TEST_PATTERN,
            writes: true,
        },
        EccTarget {
            eim: EIM_0,
            channel: 12,
            data_word: 1,
            erm: 0,
            erm_channel: 12,
            test_word: pair.wrapping_add(4),
            pattern: TEST_PATTERN,
            writes: true,
        },
    ]
}

/// Tells whether `address` is the test word of a target whose test writes it: the first double word
/// of an SRAM, or a word of the DTCM pair at `pair`. A store of a test goes to no other word, so that
/// a wrong target cannot change a value of the system (SPH-PORT-086).
pub fn is_written_test_word(address: u32, pair: u32) -> bool {
    for target in &SRAM_TARGETS {
        if target.writes && target.test_word == address {
            return true;
        }
    }
    for target in &dtcm_targets(pair) {
        if target.writes && target.test_word == address {
            return true;
        }
    }
    false
}

/// A gasket monitor on a path of core 0: its EIM_2 channel, and an address whose read by core 0
/// passes the gasket. An injection into a gasket monitor changes only the value that the gasket
/// compares, not the data of the transfer (section 50.1.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GasketTarget {
    /// The channel of EIM_2.
    pub channel: u8,
    /// The address of the read that passes the gasket.
    pub read: u32,
}

/// The descriptor word of a gasket channel that holds bits 31:0 of its monitor error injection
/// (Table 277).
pub const GASKET_WORD: u8 = 2;
/// One inverted bit of the monitor of a gasket.
pub const GASKET_MASK: u32 = 1;

/// The gasket monitors that a read of core 0 passes: PRAM0, PRAM1 and PRAM2, on EIM_2 channels 9, 10
/// and 15, with a read of the first double word of SRAM0, SRAM1 and SRAM2, and TCM_PRAM on channel
/// 11, which a read of SRAM2 also passes (Table 277; on the FRDM-A-S32K358 each of these reads
/// gives the alarm of its monitor). The gaskets of the eDMA, the HSE, the GMAC and the AHBS ports
/// of the cores pass only the transfers of another bus master.
pub const GASKET_TARGETS: [GasketTarget; 4] = [
    GasketTarget {
        channel: 9,
        read: 0x2040_0000,
    },
    GasketTarget {
        channel: 10,
        read: 0x2044_0000,
    },
    GasketTarget {
        channel: 15,
        read: 0x2048_0000,
    },
    GasketTarget {
        channel: 11,
        read: 0x2048_0000,
    },
];

/// An XBIC instance on a path of core 0: its base, the target port of a path that core 0 reaches
/// through it, and an address whose read by core 0 takes that port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XbicTarget {
    /// The base of the XBIC instance (section 18.6.1).
    pub base: usize,
    /// The target port of the path (Table 69).
    pub port: u32,
    /// The address of the read that takes the port.
    pub read: u32,
}

/// EIR of an XBIC instance (section 18.6.3).
pub const XBIC_EIR: usize = 0x4;
/// EIR.EIE (bit 31): the error injection is enabled.
pub const XBIC_EIE: u32 = 1 << 31;
/// The logical initiator ID of CM7_0 (Table 73), which EIR.MST names.
pub const CM7_0_INITIATOR: u32 = 0;
/// The syndrome that the injection adds to the EDC of the attributes: one inverted bit. A value of
/// zero gives no error (section 18.6.3).
pub const XBIC_SYNDROME: u32 = 1;
/// ESR of an XBIC instance (section 18.6.4).
pub const XBIC_ESR: usize = 0x8;
/// ESR.VLD (bit 31): ESR and EAR describe an error. On the S32K358 a write of 1 clears it (section
/// 18.1.3).
pub const XBIC_ESR_VLD: u32 = 1 << 31;

/// The XBIC instances that core 0 reaches, on the S32K358 (Table 69): XBIC_0 of the main crossbar
/// with PRAM_0 on target port 2, XBIC_1 of the peripheral crossbar with AIPS_0 on target port 0, and
/// XBIC_4 of the TCM and PRAM crossbar with PRAM_2 on target port 0. A read of SRAM0, of CR0 of ERM_1
/// on AIPS_0, and of SRAM2 takes each path. XBIC_2 of the eDMA crossbar passes only the transfers of
/// the eDMA.
pub const XBIC_TARGETS: [XbicTarget; 3] = [
    XbicTarget {
        base: 0x4020_4000,
        port: 2,
        read: 0x2040_0000,
    },
    XbicTarget {
        base: 0x4020_8000,
        port: 0,
        read: 0x4000_C000,
    },
    XbicTarget {
        base: 0x4040_8000,
        port: 0,
        read: 0x2048_0000,
    },
];

/// Gives the value of EIR that injects an error into the transfers of initiator `initiator` to target
/// port `port`: EIE, SLV in bits 14:12, MST in bits 11:8 and [`XBIC_SYNDROME`] in bits 7:0 (section
/// 18.6.3). A port above 7 or an initiator above 15 gives zero, which injects nothing.
pub fn xbic_eir(port: u32, initiator: u32) -> u32 {
    if port > 7 || initiator > 15 {
        return 0;
    }
    let slv = port.checked_shl(12).unwrap_or(0);
    let mst = initiator.checked_shl(8).unwrap_or(0);
    XBIC_EIE | slv | mst | XBIC_SYNDROME
}

/// The register access of the injection tests. The target build gives each step its access.
pub trait InjectionSteps {
    /// Writes `value` to the word at `address` with a store of the processor.
    fn write_word(&mut self, address: u32, value: u32);
    /// Writes word `word` of the descriptor of channel `channel` of the EIM at `eim`. The write
    /// disables the channel (section 50.4).
    fn write_descriptor(&mut self, eim: usize, channel: u8, word: u8, value: u32);
    /// Enables channel `channel` in EICHEN of the EIM at `eim`. No injection starts before GEIEN.
    fn enable_channel(&mut self, eim: usize, channel: u8);
    /// Sets or clears GEIEN of the EIM at `eim`.
    fn set_injection(&mut self, eim: usize, on: bool);
    /// Sets GEIEN of the EIM at `eim`, reads the word at `address`, and clears GEIEN, with no other
    /// memory access between the two writes and no fault on a bus error of the read
    /// (SPH-ARCH-V7M-022). Gives the value that the read returned.
    fn read_injected(&mut self, eim: usize, address: u32) -> u32;
    /// Writes zero to EICHEN of the EIM at `eim`.
    fn disable_channels(&mut self, eim: usize);
    /// Reads and resets the count of corrected errors of channel `channel` of ERM `erm`, clears its
    /// single-bit flag, and gives the count.
    fn take_corrected(&mut self, erm: usize, channel: u8) -> u32;
    /// Waits a bounded time for the non-correctable flag of channel `channel` of ERM `erm`, clears it,
    /// and tells whether it came.
    fn take_non_correctable(&mut self, erm: usize, channel: u8) -> bool;
    /// Waits a bounded time for the status of FCCU channel `ncf`, and tells whether it came.
    fn ncf_raised(&mut self, ncf: u32) -> bool;
    /// Tells whether the status of FCCU channel `ncf` stays clear for a bounded wait.
    fn ncf_quiet(&mut self, ncf: u32) -> bool;
    /// Clears the status of FCCU channel `ncf`, and tells whether the FCCU returns to NORMAL.
    fn clear_ncf(&mut self, ncf: u32) -> bool;
    /// Writes `eir` to EIR of the XBIC instance at `xbic`.
    fn set_xbic_injection(&mut self, xbic: usize, eir: u32);
    /// Writes [`XBIC_ESR_VLD`] to ESR of the XBIC instance at `xbic`, and tells whether ESR.VLD then
    /// reads zero.
    fn clear_xbic_status(&mut self, xbic: usize) -> bool;
    /// Reads the word at `address` with a load of the processor.
    fn read_word(&mut self, address: u32) -> u32;
    /// Sets or clears FCCU_SW_NCF0 of DCMRWF1, and keeps each other bit (SPH-CHIP-S32K3-043).
    fn set_software_notification(&mut self, on: bool);
}

/// Tests the software notification (SPH-CHIP-S32K3-044): FCCU_SW_NCF0 on, the status of NCF\[7\],
/// then FCCU_SW_NCF0 off and the clear of the status. The bit goes off before the clear, because the
/// FCCU latches again the status of a source that still asserts its fault. Gives true when the
/// status arrives and clears.
pub fn test_software_notification<S: InjectionSteps>(steps: &mut S) -> bool {
    steps.set_software_notification(true);
    let raised = steps.ncf_raised(NCF_SOFTWARE);
    steps.set_software_notification(false);
    let cleared = steps.clear_ncf(NCF_SOFTWARE);
    raised && cleared
}

/// Tests one gasket monitor (SPH-CHIP-S32K3-038): an inverted bit of its monitor during one read
/// that passes the gasket, then the end of the injection. The status of NCF\[1\] must arrive and
/// clear.
pub fn test_gasket<S: InjectionSteps>(steps: &mut S, target: &GasketTarget) -> bool {
    steps.write_descriptor(EIM_2, target.channel, GASKET_WORD, GASKET_MASK);
    steps.enable_channel(EIM_2, target.channel);
    let _ = steps.read_injected(EIM_2, target.read);
    steps.disable_channels(EIM_2);
    steps.write_descriptor(EIM_2, target.channel, GASKET_WORD, 0);
    let raised = steps.ncf_raised(NCF_INTERCONNECT);
    let cleared = steps.clear_ncf(NCF_INTERCONNECT);
    raised && cleared
}

/// Tests one XBIC instance (SPH-CHIP-S32K3-038): an error in the EDC of the attributes of the
/// transfers of core 0 to the target port, during one read that takes the port, then the end of the
/// injection. The status of NCF\[1\] must arrive and clear; the XBIC holds its error indication until
/// the FCCU clears it (section 18.3). ESR.VLD of the XBIC must then clear, so that ESR and EAR show
/// no error that the test injected (section 18.6.4).
pub fn test_xbic<S: InjectionSteps>(steps: &mut S, target: &XbicTarget) -> bool {
    steps.set_xbic_injection(target.base, xbic_eir(target.port, CM7_0_INITIATOR));
    let _ = steps.read_word(target.read);
    steps.set_xbic_injection(target.base, 0);
    let raised = steps.ncf_raised(NCF_INTERCONNECT);
    let cleared = steps.clear_ncf(NCF_INTERCONNECT);
    let recorded = steps.clear_xbic_status(target.base);
    raised && cleared && recorded
}

/// Tests the lockstep comparator (SPH-CHIP-S32K3-034): an inverted input through EIM_0 channel 16 for
/// as long as the status of NCF\[0\] takes to arrive, then the end of the injection and the clear of
/// the status. Gives true when the status arrives and clears.
pub fn test_lockstep<S: InjectionSteps>(steps: &mut S) -> bool {
    steps.write_descriptor(EIM_0, LOCKSTEP_CHANNEL, LOCKSTEP_WORD, LOCKSTEP_MASK);
    steps.enable_channel(EIM_0, LOCKSTEP_CHANNEL);
    steps.set_injection(EIM_0, true);
    let raised = steps.ncf_raised(NCF_LOCKSTEP);
    steps.set_injection(EIM_0, false);
    steps.disable_channels(EIM_0);
    steps.write_descriptor(EIM_0, LOCKSTEP_CHANNEL, LOCKSTEP_WORD, 0);
    let cleared = steps.clear_ncf(NCF_LOCKSTEP);
    raised && cleared
}

/// Tests one ECC (SPH-CHIP-S32K3-035, SPH-CHIP-S32K3-036). The test word gets its pattern when the
/// target writes it, and each count of the ERM channel is reset. A read with one inverted bit must
/// give the pattern, one corrected error and no status of NCF\[2\]. A read with two inverted bits
/// must give the non-correctable flag and the status of NCF\[2\]. The test then clears the status and
/// the count, and writes zero to a test word that it wrote. Gives true when each result holds.
pub fn test_ecc<S: InjectionSteps>(steps: &mut S, target: &EccTarget) -> bool {
    if target.writes {
        steps.write_word(target.test_word, target.pattern);
    }
    let _ = steps.take_corrected(target.erm, target.erm_channel);
    let corrected = inject(steps, target, SINGLE_BIT);
    let single = corrected == target.pattern
        && steps.take_corrected(target.erm, target.erm_channel) == 1
        && steps.ncf_quiet(NCF_RAM);
    let _ = inject(steps, target, DOUBLE_BIT);
    let double =
        steps.take_non_correctable(target.erm, target.erm_channel) && steps.ncf_raised(NCF_RAM);
    let cleared = steps.clear_ncf(NCF_RAM);
    let _ = steps.take_corrected(target.erm, target.erm_channel);
    if target.writes {
        steps.write_word(target.test_word, 0);
    }
    single && double && cleared
}

/// Makes one read of the test word of `target` with the inverted bits `mask` in bits 31:0 of its read
/// data, then disables the channel and clears the mask. Gives the value of the read.
fn inject<S: InjectionSteps>(steps: &mut S, target: &EccTarget, mask: u32) -> u32 {
    steps.write_descriptor(target.eim, target.channel, target.data_word, mask);
    steps.enable_channel(target.eim, target.channel);
    let value = steps.read_injected(target.eim, target.test_word);
    steps.disable_channels(target.eim);
    steps.write_descriptor(target.eim, target.channel, target.data_word, 0);
    value
}

#[cfg(test)]
mod tests;
