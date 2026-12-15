// @relation(SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-025, SPH-CHIP-S32K3-026, SPH-CHIP-S32K3-027, SPH-PORT-087, SPH-CHIP-S32K3-032, SPH-CHIP-S32K3-039, SPH-CHIP-S32K3-041, SPH-CHIP-S32K3-043, SPH-CHIP-S32K3-051, SPH-PORT-113, SPH-PORT-114, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The memory error reports and the fault reactions of the S32K358: ERM_0 and ERM_1 (S32K3 reference
//! manual, chapter 51; SPH-CHIP-S32K3-025), and the FCCU (chapter 52; SPH-CHIP-S32K3-024,
//! SPH-CHIP-S32K3-026, SPH-CHIP-S32K3-027). The register values and the decisions are here, so that a
//! host test checks them; the register access is in the target build.
//!
//! The FCCU takes NCF\[0\] (the lockstep pair and the core lockup), NCF\[1\] (the interconnect), NCF\[2\]
//! (the ECC of the RAM, the TCM and the caches), NCF\[3\] (the flash), NCF\[4\] (the supplies) and
//! NCF\[7\] (the software notification of the safe state) (Table 296). Each of them enters the ALARM
//! state with its interrupt and then the FAULT state with the EOUT signal; no channel resets the
//! chip, because the safe state commands no reset (SPH-CHIP-S32K3-010). The interrupt commands the
//! safe state, and the FAULT state of NCF\[0\] to NCF\[4\] raises the non-maskable interrupt, which
//! commands it when the interrupt did not run (SPH-CHIP-S32K3-041). Section 52.1.6 states that a
//! reaction weaker than the functional reset that NXP recommends for NCF\[0\] to NCF\[3\] "is not
//! guaranteed". NCF\[5\] reports a debug activation and NCF\[6\] the interrupt monitor, so both
//! stay disabled.

use crate::monitors::CMU_0_IRQ;

/// The base of ERM_0 and ERM_1 (sections 51.5.1 and 51.6.1).
pub const ERM_BASES: [usize; 2] = [0x4025_C000, 0x4000_C000];
/// The channels of ERM_0 and of ERM_1 that the chip layer enables, with the memory of each (Table
/// 292 for ERM_0; Table 294 gives SRAM2 on channel 0 of ERM_1). ERM_0: SRAM0 and SRAM1 (0, 1), the
/// caches of CM7_0 (2 to 5), the TCM of CM7_0 (10 to 12) and the three ports of the flash (17 to
/// 19). The memories of CM7_1, the checker of the lockstep pair, and of CM7_2, which runs no code,
/// are not enabled. The TCD of the eDMA (16) is not enabled: the registers of a channel need the
/// clock of its memory (section 51.5), and the clock of the eDMA is off after reset (Table 263).
/// FCCU NCF\[2\] still reports its uncorrectable errors.
pub const ERM_CHANNELS: [&[u8]; 2] = [&[0, 1, 2, 3, 4, 5, 10, 11, 12, 17, 18, 19], &[0]];
/// The RAM channels of [`ERM_CHANNELS`]: each channel but the flash ports.
pub const ERM_RAM_CHANNELS: [&[u8]; 2] = [&[0, 1, 2, 3, 4, 5, 10, 11, 12], &[0]];
/// The flash channels of [`ERM_CHANNELS`]: the three ports of the flash, on ERM_0.
pub const ERM_FLASH_CHANNELS: [&[u8]; 2] = [&[17, 18, 19], &[]];

/// Gives the register index (CRn and SRn) and the bit of the single-bit event of channel `channel`,
/// and the bit of its non-correctable event: CRk holds channels 8k to 8k + 7, channel `8k + m` at
/// bit 31 - 4m (ESCIE, SBC) and bit 30 - 4m (ENCIE, NCE) (sections 51.5.2 and 51.5.5).
pub const fn erm_bits(channel: u8) -> (usize, u32, u32) {
    let index = channel >> 3;
    let within = u32::from_le_bytes([channel & 7, 0, 0, 0]);
    let shift = 31_u32.saturating_sub(within.saturating_mul(4));
    let single = 1_u32 << shift;
    let multi = single >> 1;
    let register = if index == 0 {
        0
    } else if index == 1 {
        1
    } else {
        2
    };
    (register, single, multi)
}

/// Gives the value of CRn for register `register`: ENCIE of each enabled channel of the register,
/// the interrupt of a non-correctable event. ESCIE stays clear: the ERM records a single-bit event
/// and counts it in CORR_ERR_CNTn with no interrupt (section 51.3.1), and the self-test step reads
/// the count.
pub const fn erm_control(channels: &[u8], register: usize) -> u32 {
    let mut value = 0_u32;
    let mut rest = channels;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one channel of the list.
    while let Some((channel, tail)) = rest.split_first() {
        let (index, _single, multi) = erm_bits(*channel);
        if index == register {
            value |= multi;
        }
        rest = tail;
    }
    value
}

/// Gives the mask of the single-bit events of the channels `channels` in SRn `register`.
pub const fn erm_single_mask(channels: &[u8], register: usize) -> u32 {
    erm_control(channels, register) << 1
}

/// Gives the offset of CORR_ERR_CNTn of channel `channel`: 0x108 plus 0x10 times the channel
/// (section 51.5.10).
pub const fn erm_count_offset(channel: u8) -> usize {
    let mut offset: usize = 0x108;
    let mut count: u8 = 0;
    // HA-ALLOW(HA-BOUNDED-LOOP): one pass for each channel below `channel`, at most 255.
    while count < channel {
        offset = offset.saturating_add(0x10);
        count = count.saturating_add(1);
    }
    offset
}

/// The offsets of CR0 to CR2 and of SR0 to SR2 (section 51.5.1).
pub const ERM_CR: [usize; 3] = [0x0, 0x4, 0x8];
/// SR0 to SR2.
pub const ERM_SR: [usize; 3] = [0x10, 0x14, 0x18];
/// The mask of the non-correctable events in an SRn: NCE of each of its eight channels.
pub const ERM_NCE_MASK: u32 = 0x4444_4444;
/// The mask of the single-bit events in an SRn.
pub const ERM_SBC_MASK: u32 = 0x8888_8888;
/// CORR_ERR_CNTn.COUNT (bits 7:0): it counts the corrected errors and stops at 255 (section
/// 51.5.10).
pub const ERM_COUNT_MASK: u32 = 0xFF;

/// Tells whether a value of an SRn holds a non-correctable event of an enabled channel.
pub const fn erm_uncorrectable(status: u32, enabled: u32) -> bool {
    status & enabled & ERM_NCE_MASK != 0
}

/// PRTN1_COFB0_CLKEN bit 23 (REQ23) and PRTN0_COFB0_CLKEN bit 3 (REQ3): the clocks of ERM_0 and of
/// ERM_1, which are off after reset (section 46.1, Table 263).
pub const REQ_ERM: [(u32, u32); 2] = [(1, 23), (0, 3)];

/// The base of the FCCU (section 52.7.1.1).
pub const FCCU: usize = 0x4038_4000;
/// CTRL, CTRLK, CFG, NCF_CFG0, NCFS_CFG0, NCF_S0, NCFK, NCF_E0, NCF_TOE0, STAT, NCFF, TRANS_LOCK,
/// PERMNT_LOCK, IRQ_ALARM_EN0, NMI_EN0 and EOUT_SIG_EN0 (section 52.7.1.1).
pub const FCCU_CTRL: usize = 0x00;
/// CTRLK.
pub const FCCU_CTRLK: usize = 0x04;
/// CFG.
pub const FCCU_CFG: usize = 0x08;
/// NCF_CFG0.
pub const FCCU_NCF_CFG0: usize = 0x1C;
/// NCFS_CFG0.
pub const FCCU_NCFS_CFG0: usize = 0x4C;
/// NCF_S0.
pub const FCCU_NCF_S0: usize = 0x80;
/// NCFK.
pub const FCCU_NCFK: usize = 0x90;
/// NCF_E0.
pub const FCCU_NCF_E0: usize = 0x94;
/// NCF_TOE0.
pub const FCCU_NCF_TOE0: usize = 0xA4;
/// NCF_TO, the alarm timeout (section 52.7.1.11).
pub const FCCU_NCF_TO: usize = 0xB4;
/// STAT.
pub const FCCU_STAT: usize = 0xC0;
/// NCFF.
pub const FCCU_NCFF: usize = 0xDC;
/// TRANS_LOCK.
pub const FCCU_TRANS_LOCK: usize = 0xF0;
/// PERMNT_LOCK.
pub const FCCU_PERMNT_LOCK: usize = 0xF4;
/// IRQ_ALARM_EN0.
pub const FCCU_IRQ_ALARM_EN0: usize = 0xFC;
/// NMI_EN0.
pub const FCCU_NMI_EN0: usize = 0x10C;
/// EOUT_SIG_EN0.
pub const FCCU_EOUT_SIG_EN0: usize = 0x11C;

/// The channels NCF\[0\] to NCF\[4\] and NCF\[7\] (SPH-CHIP-S32K3-024).
pub const NCF_CHANNELS: u32 = 0b1001_1111;
/// The numbers of the channels of [`NCF_CHANNELS`], for the fake faults of NCFF.
pub const NCF_NUMBERS: [u32; 6] = [0, 1, 2, 3, 4, 7];
/// NCF\[7\], the software notification, which the safe state raises (Table 296,
/// SPH-CHIP-S32K3-043).
pub const NCF_SOFTWARE: u32 = 7;
/// The channels whose FAULT state raises the non-maskable interrupt: NCF\[0\] to NCF\[4\], not
/// NCF\[7\], which only the safe state raises (SPH-CHIP-S32K3-041).
pub const NMI_CHANNELS: u32 = 0b1_1111;

/// DCMRWF1 of DCM_GPR, which holds the software NCFs and the interface select of the GMAC (section
/// 38.2.48).
pub const DCMRWF1: usize = 0x600;
/// DCMRWF1.FCCU_SW_NCF0 (bit 2): software NCF 0, which reaches NCF\[7\] when DCMRWD5.SW_NCF_0_EN is
/// set (sections 38.2.35 and 38.2.48).
pub const FCCU_SW_NCF0: u32 = 1 << 2;

/// Gives the value of DCMRWF1 with FCCU_SW_NCF0 set and each other bit as it was: the software
/// notification of the safe state (SPH-CHIP-S32K3-043).
pub const fn with_software_notification(dcmrwf1: u32) -> u32 {
    dcmrwf1 | FCCU_SW_NCF0
}

/// Gives the value of DCMRWF1 with FCCU_SW_NCF0 clear and each other bit as it was, for the end of
/// the test of the notification (SPH-CHIP-S32K3-044).
pub const fn without_software_notification(dcmrwf1: u32) -> u32 {
    dcmrwf1 & !FCCU_SW_NCF0
}

/// The key of CTRLK for OP1, the CONFIG state, and for OP2, the NORMAL state (section 52.7.1.3).
pub const KEY_OP1: u32 = 0x9137_56AF;
/// The key of CTRLK for OP2.
pub const KEY_OP2: u32 = 0x825A_132B;
/// CTRL.OPR of OP1 and OP2 (section 52.7.1.2).
pub const OP1: u32 = 0x01;
/// OP2.
pub const OP2: u32 = 0x02;
/// CTRL.OPS (bits 7:6), and its value Successful.
pub const OPS_MASK: u32 = 0b11 << 6;
/// OPS = Successful.
pub const OPS_SUCCESSFUL: u32 = 0b11 << 6;
/// The key of NCFK before a clear of NCF_S0 (section 52.7.1.8).
pub const KEY_NCF_STATUS: u32 = 0xAB34_98FE;
/// TRANS_LOCK = 0xBC opens the configuration; PERMNT_LOCK = 0xFF locks it until the FCCU resets
/// (sections 52.7.1.22 and 52.7.1.23).
pub const TRANS_UNLOCK: u32 = 0xBC;
/// PERMNT_LOCK value.
pub const PERMANENT_LOCK: u32 = 0xFF;
/// STAT.STATUS (bits 2:0), and its values NORMAL, CONFIG, ALARM and FAULT (section 52.7.1.14).
pub const STATUS_MASK: u32 = 0b111;
/// STATUS = NORMAL.
pub const STATUS_NORMAL: u32 = 0b000;
/// STATUS = ALARM.
pub const STATUS_ALARM: u32 = 0b010;

/// CFG: FCCU_SET_AFTER_RESET (bit 24) activates the EOUT signals, FCCU_SET_CLEAR = 00b gives them to
/// the state machine, and FOM = 010b selects the Bi-Stable protocol, with PS = 0 (section 52.7.1.4).
pub const CFG_VALUE: u32 = (1 << 24) | (0b010 << 6);
/// CFG with the EOUT signals inactive. The configuration writes it before [`CFG_VALUE`]: the EOUT
/// signals of the Bi-Stable protocol take opposite levels only when FCCU_SET_AFTER_RESET goes from
/// 0 to 1 (section 52.3.5), and earlier code can leave it at 1 (SPH-CHIP-S32K3-051).
pub const CFG_INACTIVE: u32 = 0b010 << 6;
/// NCF_CFG0: each channel software-recoverable, the reset value (section 52.7.1.5), so that the
/// status of a fault stays until the software clears it.
pub const NCF_CFG0_VALUE: u32 = 0xFF;
/// NCFS_CFG0: no functional reset for any channel (section 52.7.1.6).
pub const NCFS_CFG0_VALUE: u32 = 0;
/// NCF_TOE0: the ALARM state before the FAULT state for each enabled channel (section 52.7.1.10).
pub const NCF_TOE0_VALUE: u32 = NCF_CHANNELS;
/// NCF_TO: 240 000 periods of the safe clock FIRC, 5 ms at 48 MHz, from the ALARM state to the FAULT
/// state and EOUT (section 52.7.1.11; SPH-CHIP-S32K3-039). It is the reset value, written so that
/// the configuration does not depend on the state that earlier code left.
pub const NCF_TO_VALUE: u32 = 0x0003_A980;
/// FOSU_COUNT, the timer of the FOSU in periods of FIRC (section 52.1.4). The alarm timeout is
/// shorter, as section 52.7.1.11 requires, so that the FOSU does not reset the chip while the FCCU is
/// in the ALARM state.
pub const FOSU_COUNT: u32 = 0x0006_9780;
/// IRQ_ALARM_EN0: the interrupt of the ALARM state for each enabled channel (section 52.7.1.25).
pub const IRQ_ALARM_EN0_VALUE: u32 = NCF_CHANNELS;
/// NMI_EN0: the non-maskable interrupt in the FAULT state of [`NMI_CHANNELS`] (section 52.7.1.26).
/// The FCCU asserts it to each core until it leaves the FAULT state (section 52.3.2).
pub const NMI_EN0_VALUE: u32 = NMI_CHANNELS;
/// EOUT_SIG_EN0: EOUT signalling for each enabled channel. Section 52.7.1.27 requires it for each
/// enabled channel, or the FOSU commands a destructive reset.
pub const EOUT_SIG_EN0_VALUE: u32 = NCF_CHANNELS;

/// The configuration registers of the FCCU, as offset and value, in the order of the write: NCF_E0
/// last, so that no channel is enabled with a part of its reaction (section 52.5.2.3). The read-back
/// after the lock reads each of them (SPH-CHIP-S32K3-032).
pub const FCCU_CONFIGURATION: [(usize, u32); 9] = [
    (FCCU_CFG, CFG_VALUE),
    (FCCU_NCF_CFG0, NCF_CFG0_VALUE),
    (FCCU_NCFS_CFG0, NCFS_CFG0_VALUE),
    (FCCU_NCF_TOE0, NCF_TOE0_VALUE),
    (FCCU_NCF_TO, NCF_TO_VALUE),
    (FCCU_IRQ_ALARM_EN0, IRQ_ALARM_EN0_VALUE),
    (FCCU_NMI_EN0, NMI_EN0_VALUE),
    (FCCU_EOUT_SIG_EN0, EOUT_SIG_EN0_VALUE),
    (FCCU_NCF_E0, NCF_CHANNELS),
];

/// The interrupt of the non-correctable ECC errors of ERM_0 and ERM_1, and the interrupt of the
/// ALARM state of the FCCU, on the S32K358 (interrupt map of the reference manual).
pub const ERM_MULTI_IRQ: u8 = 37;
/// The interrupt of the ALARM state of the FCCU.
pub const FCCU_ALARM_IRQ: u8 = 189;
/// The fault interrupts of the chip layer (SPH-SHIM-063). Each of them reports only an
/// uncorrectable fault: the ERM interrupt only a non-correctable ECC error, because ESCIE stays
/// clear, the FCCU interrupt only the ALARM state of an enabled channel, and the interrupt of CMU_0
/// only a frequency of FXOSC outside its thresholds (SPH-CHIP-S32K3-045). So each of them commands
/// the safe state, the default of `Chip::fault_report`.
pub const FAULT_IRQS: [u8; 3] = [ERM_MULTI_IRQ, FCCU_ALARM_IRQ, CMU_0_IRQ];

/// Gives the corrected errors of a value of CORR_ERR_CNTn (section 51.5.10).
pub const fn erm_corrected(count: u32) -> u32 {
    count & ERM_COUNT_MASK
}

/// The steps of the configuration of the FCCU. The target build gives each step its register
/// access.
pub trait FccuSteps {
    /// Writes TRANS_LOCK with the unlock value.
    fn unlock(&mut self);
    /// Reads STAT.STATUS.
    fn status(&mut self) -> u32;
    /// Runs the operation `op` with the key `key`, and gives true when CTRL.OPS reads Successful.
    fn run(&mut self, key: u32, op: u32) -> bool;
    /// Clears the status of NCF\[0\] to NCF\[3\] that an earlier fault left, then writes the
    /// configuration registers, in CONFIG state.
    fn write_configuration(&mut self);
    /// Clears the status of channel `channel` in NCF_S0, after the key of NCFK, and gives true when
    /// the FCCU then returns to the NORMAL state within a bounded wait (section 52.3.6.2.3).
    fn clear_status(&mut self, channel: u32) -> bool;
    /// Injects a fake fault on channel `channel` with NCFF, and gives true when the FCCU then reads
    /// the ALARM state, the reaction of an enabled channel with its ALARM state enabled (section
    /// 52.3.4), within a bounded wait.
    fn inject(&mut self, channel: u32) -> bool;
    /// Runs the start-up test of each hardware safety mechanism that reports to the FCCU, and gives
    /// true when each passes (SPH-PORT-113). Each test clears the status that it set.
    fn test_mechanisms(&mut self) -> bool;
    /// Writes PERMNT_LOCK with the lock value.
    fn lock(&mut self);
    /// Reads each register of [`FCCU_CONFIGURATION`], and gives true when each holds its value
    /// (SPH-CHIP-S32K3-032).
    fn configuration_holds(&mut self) -> bool;
}

/// Configures the FCCU (SPH-CHIP-S32K3-024), tests the path of each channel with a fake fault
/// (SPH-CHIP-S32K3-026), tests each hardware safety mechanism that reports to it (SPH-PORT-113),
/// locks the configuration (SPH-CHIP-S32K3-027) and reads it back (SPH-CHIP-S32K3-032). Gives false
/// when a step fails: the FCCU is not in NORMAL at the start, an operation does not succeed, a fake
/// fault does not set its status, a mechanism test fails, or a register does not read back. The
/// caller then commands the safe state.
///
/// The fake faults and the mechanism tests run in NORMAL state, after the configuration, so that
/// each takes the path to its reaction: the ALARM state, which raises the interrupt. The interrupt
/// of the FCCU is not yet routed to CM7_0, so no injected fault interrupts the processor. The status
/// of each channel is cleared after its fault, within the ALARM timeout, so the FCCU returns to
/// NORMAL and never enters the FAULT state or drives EOUT (section 52.3.4). The lock comes after the
/// tests, and the read-back after the lock, so that it reads the configuration that the tasks run
/// with.
pub fn configure_fccu<S: FccuSteps>(steps: &mut S) -> bool {
    steps.unlock();
    if steps.status() & STATUS_MASK != STATUS_NORMAL {
        return false;
    }
    if !steps.run(KEY_OP1, OP1) {
        return false;
    }
    steps.write_configuration();
    if !steps.run(KEY_OP2, OP2) {
        return false;
    }
    for channel in NCF_NUMBERS {
        let arrived = steps.inject(channel);
        let normal = steps.clear_status(channel);
        if !(arrived && normal) {
            return false;
        }
    }
    if !steps.test_mechanisms() {
        return false;
    }
    steps.lock();
    steps.configuration_holds()
}

#[cfg(test)]
mod tests;
