// @relation(SPH-CHIP-S32K3-002, SPH-CHIP-S32K3-003, SPH-CHIP-S32K3-004, SPH-CHIP-S32K3-005, SPH-CHIP-S32K3-006, SPH-CHIP-S32K3-007, SPH-CHIP-S32K3-008, SPH-CHIP-S32K3-009, SPH-CHIP-S32K3-010, SPH-CHIP-S32K3-011, SPH-CHIP-S32K3-012, SPH-CHIP-S32K3-013, SPH-CHIP-S32K3-014, SPH-PORT-059, SPH-PORT-060, SPH-PORT-061, SPH-PORT-063, SPH-PORT-064, SPH-PORT-076, SPH-CHIP-S32K3-015, SPH-CHIP-S32K3-016, SPH-CHIP-S32K3-018, SPH-CHIP-S32K3-019, SPH-CHIP-S32K3-020, SPH-PORT-096, SPH-PORT-097, SPH-PORT-098, SPH-PORT-091, SPH-PORT-100, SPH-PORT-085, SPH-PORT-099, SPH-STK-054, SPH-CHIP-S32K3-029, SPH-PORT-101, SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-026, SPH-CHIP-S32K3-027, SPH-CHIP-S32K3-025, SPH-PORT-087, SPH-SHIM-063, SPH-CHIP-S32K3-042, SPH-CHIP-S32K3-043, SPH-CHIP-S32K3-044, SPH-CHIP-S32K3-045, SPH-CHIP-S32K3-046, SPH-CHIP-S32K3-047, SPH-CHIP-S32K3-048, SPH-CHIP-S32K3-049, SPH-CHIP-S32K3-050, SPH-CHIP-S32K3-051, SPH-CHIP-S32K3-052, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The register access of the chip layer for the S32K358. Each address and field is from the S32K3
//! reference manual: SIUL2 (chapter 10), MSCM (7.6.3), XRDC (19), the flash controller (21.7), the
//! clock generation module (25), FXOSC (28), the PLL (30), DCM_GPR (38), MC_ME (46) and STM (67).
//! Each register is a constant that the compiler checks, and each register that the layer selects at
//! run time comes from a constant array (SPH-PORT-096).

use crate::bist::{
    BistResults, STCU_ERR_STAT, STCU_LBESW0, STCU_LBSSW0, STCU_MBESW0, STCU_MBSSW0, STCU2,
    bist_passed,
};
use crate::checks::{
    CHECK_BIST_RESULTS, CHECK_CLOCK_MONITORS, CHECK_DTCM_ECC, CHECK_EIM_CLOCK, CHECK_EOUT_PADS,
    CHECK_ERM, CHECK_FAULT_MONITORING, CHECK_FCCU, CHECK_FCCU_READ_BACK, CHECK_INTERCONNECT,
    CHECK_INTERCONNECT_ENABLE, CHECK_ITCM_ECC, CHECK_LOCKSTEP_COMPARATOR, CHECK_LOCKSTEP_MODE,
    CHECK_SOFTWARE_NOTIFICATION, CHECK_SRAM_ECC, CHECK_TCM_MONITORING, DCM_GPR, DCMROF19, DCMRWD4,
    ENEDC, ENEDC_VALUE, ENEDC1, ENEDC1_VALUE, FAILED_CHECK_NONE, FAULT_MONITORING, MSCM,
    StartUpSteps, erm_control_holds, interconnect_checks_hold, lockstep_enabled, monitoring_holds,
    run_start_up_checks, tcm_monitoring_holds, with_tcm_monitoring,
};
use crate::clock::{ALARM_IRQ, Clock, alarm_compare};
use crate::crc_unit::{
    CRC_POLYNOMIAL, CRC_SEED, CTRL_CRC32C, CTRL_WAS, data_word, in_flash, unit_writes,
};
use crate::device_id::{UID_WORDS, device_id_of};
use crate::eout::{EoutPads, EoutReading, GPDI, eout_pads_hold, gpdi_word, pad_level};
use crate::faults::{
    CFG_INACTIVE, DCMRWF1, ERM_CHANNELS, ERM_CR, ERM_FLASH_CHANNELS, ERM_RAM_CHANNELS, ERM_SR,
    FAULT_IRQS, FCCU, FCCU_CFG, FCCU_CONFIGURATION, FCCU_CTRL, FCCU_CTRLK, FCCU_NCF_S0, FCCU_NCFF,
    FCCU_NCFK, FCCU_PERMNT_LOCK, FCCU_STAT, FCCU_TRANS_LOCK, FccuSteps, KEY_NCF_STATUS,
    NCF_CHANNELS, OPS_MASK, OPS_SUCCESSFUL, PERMANENT_LOCK, REQ_ERM, STATUS_ALARM, STATUS_MASK,
    STATUS_NORMAL, TRANS_UNLOCK, configure_fccu, erm_bits, erm_control, erm_corrected,
    erm_count_offset, erm_single_mask, erm_uncorrectable, with_software_notification,
    without_software_notification,
};
use crate::gmac::{MUX_CSC_RMII, MUX_DC_BY_ONE, rmii_selected, switched_to_rmii};
use crate::identity::{MIDR1_OFFSET, SIUL2_BASE, is_s32k358};
use crate::injection::{
    EICHEN, EIM_0, EIM_2, EIMCR, EIMCR_GEIEN, EccTarget, GASKET_TARGETS, ITCM_TARGET,
    InjectionSteps, SRAM_TARGETS, XBIC_EIR, XBIC_ESR, XBIC_ESR_VLD, XBIC_TARGETS, channel_enable,
    descriptor_offset, dtcm_targets, is_written_test_word, test_ecc, test_gasket, test_lockstep,
    test_software_notification, test_xbic,
};
use crate::mechanisms::SAFETY_MECHANISMS;
use crate::memory::{DTCM_END, DTCM_START};
use crate::monitors::{
    CMU_0, CMU_GCR, CMU_HTCR, CMU_IER, CMU_LTCR, CMU_RCCR, CMU_SR, GCR_FCE, MonitorSteps, REQ_CMU,
    SR_EVENTS, SR_RS, Thresholds, clock_monitors, clocks_hold, test_and_start_monitors,
};
use crate::oscillator::multiplier;
use crate::peripherals::TaskPeripheral;
use crate::pins::ControlledPin;
use crate::ram::{TESTED_DOUBLES, TESTED_WORDS};
use crate::registers::{Areas, reg};
use crate::reset::{
    ResetSteps, RoutingWrites, SRAM_END, SRAM_START, reset_sequence, route_interrupts,
};
use crate::selftest::{CLOCK_MONITORS_STEP, FLASH_ERRORS_STEP, RAM_ERRORS_STEP, SELF_TEST_STEPS};
use crate::xrdc::{
    Buffer, Controller, Domain, Plan, VALID_LOCKED, access_word, core_assignment, dma_assignment,
    peripheral_slot, plan, region_words, writable_slot,
};
use core::marker::PhantomData;
use core::sync::atomic::{AtomicU32, Ordering};
use hs_sophron_register::{Register, RegisterArray};
use hs_sophron_shim_core::{
    AfterRamTest, Area, Chip, InjectedRead, Mechanism, Processor, Ram, RamAccess, RamFault,
    RamPass, RamPlan, SafeStateSteps, SelfTestStep, WordWrite, apply_safe_state, start_up_ram_test,
    test_rams,
};
use hs_sophron_table::{REGION_DEVICE, RegionEntry, Table};
use hs_sophron_task::{DeviceId, TaskIndex};

/// SIUL2 (section 10.6.1).
const SIUL2: usize = SIUL2_BASE;
/// SIUL2_MIDR1: the product line letter and the part number (section 10.6.2).
const SIUL2_MIDR1: Register<u32> = reg::<SIUL2, MIDR1_OFFSET>();
/// MSCR0 to MSCR236: the configuration of each pin index up to PTH12 (section 10.6.1). A pin
/// index above PTH12 gives no register.
const SIUL2_MSCR: RegisterArray<u32> = RegisterArray::new::<Areas, SIUL2, 0x240, 4, 237>();
/// IMCR0 to IMCR473: the source of each input signal.
const SIUL2_IMCR: RegisterArray<u32> = RegisterArray::new::<Areas, SIUL2, 0xA40, 4, 474>();
/// GPDO, one byte for each pin of the eight ports of 32 pins. The bytes are big-endian in each word,
/// so the byte of pin `n` is at offset `n ^ 3`.
const SIUL2_GPDO: RegisterArray<u8> = RegisterArray::new::<Areas, SIUL2, 0x1300, 1, 256>();
/// GPDI as words: each word holds the input bytes of four pins, in the order of GPDO (section
/// 10.6.23). The register crate reads words only.
const SIUL2_GPDI: RegisterArray<u32> = RegisterArray::new::<Areas, SIUL2, GPDI, 4, 64>();
/// MSCM_IRSPRC0 to IRSPRC239: one 16-bit register for each interrupt (section 7.6.3.44).
const MSCM_IRSPRC: RegisterArray<u16> = RegisterArray::new::<Areas, 0x4026_0000, 0x880, 2, 240>();

const MC_ME: usize = 0x402D_C000;
const MC_ME_CTL_KEY: Register<u32> = reg::<MC_ME, 0x00>();
/// PRTNn_PUPD of partitions 0 to 2 (section 46.7.1).
const PRTN_PUPD: RegisterArray<u32> = RegisterArray::new::<Areas, MC_ME, 0x104, 0x200, 3>();
/// PRTNn_COFB0_CLKEN to COFB3_CLKEN of partitions 0, 1 and 2.
const PRTN_CLKEN: [RegisterArray<u32>; 3] = [
    RegisterArray::new::<Areas, MC_ME, 0x130, 4, 4>(),
    RegisterArray::new::<Areas, MC_ME, 0x330, 4, 4>(),
    RegisterArray::new::<Areas, MC_ME, 0x530, 4, 4>(),
];
/// The keys of CTL_KEY that start a partition update: the key, then its inverse.
const KEY: u32 = 0x5AF0;
const INVERTED_KEY: u32 = 0xA50F;
/// PRTN1_COFB1_CLKEN bit 24: REQ56, the clock of the PLL.
const REQ_PLL: (u32, u32) = (1, 56);
/// PRTN1_COFB0_CLKEN bit 24: REQ24, the clock of the MSCM.
const REQ_MSCM: (u32, u32) = (1, 24);
/// PRTN1_COFB0_CLKEN bit 29: REQ29, the clock of STM_0.
const REQ_STM0: (u32, u32) = (1, 29);

/// PRTN1_COFB3_CLKEN bit 0: REQ96, the clock of the CRC module (section 46.1, Table 263).
const REQ_CRC: (u32, u32) = (1, 96);

/// The CRC module (section 58.7.1.1). DATA\[LL\] is the byte at the base of DATA: bits 7:0 of the
/// little-endian word.
const CRC: usize = 0x4038_0000;
const CRC_DATA: Register<u32> = reg::<CRC, 0x00>();
const CRC_DATA_LL: Register<u8> = Register::new::<Areas, CRC, 0x00>();
const CRC_GPOLY: Register<u32> = reg::<CRC, 0x04>();
const CRC_CTRL: Register<u32> = reg::<CRC, 0x08>();

/// The registers of the FCCU that the chip layer names (section 52.7.1.1).
const FCCU_CTRL_R: Register<u32> = reg::<FCCU, FCCU_CTRL>();
const FCCU_CTRLK_R: Register<u32> = reg::<FCCU, FCCU_CTRLK>();
const FCCU_NCF_S0_R: Register<u32> = reg::<FCCU, FCCU_NCF_S0>();
const FCCU_NCFK_R: Register<u32> = reg::<FCCU, FCCU_NCFK>();
const FCCU_STAT_R: Register<u32> = reg::<FCCU, FCCU_STAT>();
const FCCU_NCFF_R: Register<u32> = reg::<FCCU, FCCU_NCFF>();
const FCCU_TRANS_LOCK_R: Register<u32> = reg::<FCCU, FCCU_TRANS_LOCK>();
const FCCU_PERMNT_LOCK_R: Register<u32> = reg::<FCCU, FCCU_PERMNT_LOCK>();
/// The word registers of the FCCU, from CTRL at 0x00 to EOUT_SIG_EN0 at 0x11C, for the write and the
/// read-back of [`FCCU_CONFIGURATION`] (section 52.7.1.1, SPH-CHIP-S32K3-032).
const FCCU_REGISTERS: RegisterArray<u32> = RegisterArray::new::<Areas, FCCU, 0, 4, 72>();
/// The word registers of ERM_0 and ERM_1, in the order of [`ERM_BASES`], from offset 0 to
/// CORR_ERR_CNT21 at 0x258 (section 51.5.1).
const ERM_REGISTERS: [RegisterArray<u32>; 2] = [
    RegisterArray::new::<Areas, 0x4025_C000, 0, 4, 151>(),
    RegisterArray::new::<Areas, 0x4000_C000, 0, 4, 151>(),
];
/// DCMROF19 of DCM_GPR, which holds the lockstep mode (section 38.2.27, SPH-CHIP-S32K3-031).
const DCMROF19_R: Register<u32> = reg::<DCM_GPR, DCMROF19>();
/// DCMRWD4 of DCM_GPR, which holds the FCCU monitoring of the TCMs (section 38.2.34,
/// SPH-CHIP-S32K3-040).
const DCMRWD4_R: Register<u32> = reg::<DCM_GPR, DCMRWD4>();
/// ENEDC and ENEDC1 of the MSCM (sections 7.6.3.41 and 7.6.3.42, SPH-CHIP-S32K3-037).
const MSCM_ENEDC: Register<u32> = reg::<MSCM, ENEDC>();
const MSCM_ENEDC1: Register<u32> = reg::<MSCM, ENEDC1>();
/// The word registers of EIM_0 and EIM_2, from EIMCR to word 15 of channel 31 at 0x8FC (section
/// 50.6.1), in the order of the index that [`eim_index`] gives.
const EIM_REGISTERS: [RegisterArray<u32>; 2] = [
    RegisterArray::new::<Areas, EIM_0, 0, 4, 576>(),
    RegisterArray::new::<Areas, EIM_2, 0, 4, 576>(),
];
/// EIR of XBIC_0, XBIC_1 and XBIC_4, the XBIC instances that core 0 reaches, with the base of each
/// (sections 18.1.1 and 18.6.3).
const XBIC_EIRS: [(usize, Register<u32>); 3] = [
    (0x4020_4000, reg::<0x4020_4000, XBIC_EIR>()),
    (0x4020_8000, reg::<0x4020_8000, XBIC_EIR>()),
    (0x4040_8000, reg::<0x4040_8000, XBIC_EIR>()),
];
/// ESR of the same XBIC instances, with the base of each (section 18.6.4).
const XBIC_ESRS: [(usize, Register<u32>); 3] = [
    (0x4020_4000, reg::<0x4020_4000, XBIC_ESR>()),
    (0x4020_8000, reg::<0x4020_8000, XBIC_ESR>()),
    (0x4040_8000, reg::<0x4040_8000, XBIC_ESR>()),
];
/// The registers of STCU2 that tell the result of a run of LBIST and MBIST (section 54.9.1,
/// SPH-CHIP-S32K3-049).
const STCU_ERR_STAT_R: Register<u32> = reg::<STCU2, STCU_ERR_STAT>();
const STCU_LBSSW0_R: Register<u32> = reg::<STCU2, STCU_LBSSW0>();
const STCU_LBESW0_R: Register<u32> = reg::<STCU2, STCU_LBESW0>();
const STCU_MBSSW0_R: Register<u32> = reg::<STCU2, STCU_MBSSW0>();
const STCU_MBESW0_R: Register<u32> = reg::<STCU2, STCU_MBESW0>();
/// The word registers of CMU_0 to CMU_6, from GCR of CMU_0 to IER of CMU_6 at 0xD4 (section 56.6.1).
const CMU_REGISTERS: RegisterArray<u32> = RegisterArray::new::<Areas, CMU_0, 0, 4, 54>();
/// PRTN2_COFB2_CLKEN bits 3 and 5: REQ67 and REQ69, the clocks of EIM_0 and EIM_2 on the S32K358,
/// which are off after reset (section 46.1).
const REQ_EIM: [(u32, u32); 2] = [(2, 67), (2, 69)];
/// The number of reads in which a status that must not come stays clear. The status of a fault
/// arrives within a few periods of the 48 MHz safe clock; this many reads of a peripheral register
/// at 240 MHz take more than ten microseconds.
const QUIET_READS: u32 = 1_000;

/// CTRL.OPS = In progress (section 52.7.1.2).
const OPS_IN_PROGRESS: u32 = 0b01 << 6;

const FXOSC: usize = 0x402D_4000;
const FXOSC_CTRL: Register<u32> = reg::<FXOSC, 0x00>();
const FXOSC_STAT: Register<u32> = reg::<FXOSC, 0x04>();
/// FXOSC_CTRL for a crystal: COMP_EN, the reset EOCV and GM_SEL, ALC on, OSCON (section 28.5).
const FXOSC_CRYSTAL_ON: u32 = 0x019D_00C1;
/// FXOSC_STAT.OSC_STAT: the oscillator is stable.
const FXOSC_STABLE: u32 = 1 << 31;

const PLL: usize = 0x402E_0000;
const PLL_PLLCR: Register<u32> = reg::<PLL, 0x00>();
const PLL_PLLSR: Register<u32> = reg::<PLL, 0x04>();
const PLL_PLLDV: Register<u32> = reg::<PLL, 0x08>();
const PLL_PLLFM: Register<u32> = reg::<PLL, 0x0C>();
const PLL_PLLFD: Register<u32> = reg::<PLL, 0x10>();
const PLL_PLLODIV0: Register<u32> = reg::<PLL, 0x80>();
const PLL_PLLODIV1: Register<u32> = reg::<PLL, 0x84>();
/// PLLCR.PLLPD: the PLL is off.
const PLL_POWER_DOWN: u32 = 1 << 31;
/// PLLSR.LOCK.
const PLL_LOCK: u32 = 1 << 2;
/// PLLDV: ODIV2 = 2 in bits 30 to 25, RDIV = 1 in bits 14 to 12; MFI is added.
const PLLDV_ODIV2_RDIV: u32 = (2 << 25) | (1 << 12);
/// PLLFM.SSCGBYP: no spread spectrum.
const PLLFM_NO_SPREAD: u32 = 1 << 30;
/// PLLODIV_0: DE and DIV = 1, PHI0 = 480 MHz / 2 = 240 MHz. PLLODIV_1: DE and DIV = 0.
const PLLODIV0_240MHZ: u32 = (1 << 31) | (1 << 16);
const PLLODIV1_480MHZ: u32 = 1 << 31;

/// FLASH0 CTL: RWSC = 7, the read wait states for 210 MHz to 240 MHz.
const FLASH_CTL: Register<u32> = reg::<0x402E_C000, 0x0C>();
const FLASH_WAIT_STATES_240MHZ: u32 = 7 << 8;

const MC_CGM: usize = 0x402D_8000;
const MUX_0_CSC: Register<u32> = reg::<MC_CGM, 0x300>();
const MUX_0_CSS: Register<u32> = reg::<MC_CGM, 0x304>();
/// MUX_0_DC_0 to MUX_0_DC_6: the dividers of mux 0.
const MUX_0_DC: [Register<u32>; 7] = [
    reg::<MC_CGM, 0x308>(),
    reg::<MC_CGM, 0x30C>(),
    reg::<MC_CGM, 0x310>(),
    reg::<MC_CGM, 0x314>(),
    reg::<MC_CGM, 0x318>(),
    reg::<MC_CGM, 0x31C>(),
    reg::<MC_CGM, 0x320>(),
];
const MUX_0_DIV_TRIG_CTRL: Register<u32> = reg::<MC_CGM, 0x334>();
const MUX_0_DIV_TRIG: Register<u32> = reg::<MC_CGM, 0x338>();
const MUX_0_DIV_UPD_STAT: Register<u32> = reg::<MC_CGM, 0x33C>();
const MUX_1_DC_0: Register<u32> = reg::<MC_CGM, 0x348>();
const MUX_1_DIV_UPD_STAT: Register<u32> = reg::<MC_CGM, 0x37C>();
/// The registers of one clock mux of MC_CGM that the RMII clocks use: `MUX_n_CSC`, `MUX_n_CSS`,
/// `MUX_n_DC_0` and `MUX_n_DIV_UPD_STAT`, at 0x00, 0x04, 0x08 and 0x3C from `MUX_n_CSC` (section 25.5).
#[derive(Clone, Copy)]
struct Mux {
    csc: Register<u32>,
    css: Register<u32>,
    dc_0: Register<u32>,
    div_upd_stat: Register<u32>,
}

/// Mux 7 gives the receive clock of the GMAC, mux 8 its transmit clock, mux 9 its PTP clock
/// (section 25.5.1).
const MUX_7: Mux = Mux {
    csc: reg::<MC_CGM, 0x4C0>(),
    css: reg::<MC_CGM, 0x4C4>(),
    dc_0: reg::<MC_CGM, 0x4C8>(),
    div_upd_stat: reg::<MC_CGM, 0x4FC>(),
};
const MUX_8: Mux = Mux {
    csc: reg::<MC_CGM, 0x500>(),
    css: reg::<MC_CGM, 0x504>(),
    dc_0: reg::<MC_CGM, 0x508>(),
    div_upd_stat: reg::<MC_CGM, 0x53C>(),
};
const MUX_9: Mux = Mux {
    csc: reg::<MC_CGM, 0x540>(),
    css: reg::<MC_CGM, 0x544>(),
    dc_0: reg::<MC_CGM, 0x548>(),
    div_upd_stat: reg::<MC_CGM, 0x57C>(),
};

/// DCM_GPR.DCMRWF1, which holds the interface select of the GMAC and the software NCFs (section
/// 38.2.48).
const DCMRWF1_R: Register<u32> = reg::<DCM_GPR, DCMRWF1>();
/// The word registers of DCM_GPR from offset 0 to DCMRWF1 at 0x600, for the enables of
/// [`FAULT_MONITORING`] (section 38.2).
const DCM_REGISTERS: RegisterArray<u32> = RegisterArray::new::<Areas, DCM_GPR, 0, 4, 0x181>();
/// The dividers of mux 0 for 240 MHz: CORE /1, AIPS_PLAT /2, AIPS_SLOW /4, HSE /2, DCM /4, LBIST /4,
/// QSPI_MEM /1 (section 24.7.2.3, Table 155). Each word is DE and the ratio minus one.
const MUX_0_DIVIDERS: [u32; 7] = [
    0x8000_0000,
    0x8001_0000,
    0x8003_0000,
    0x8001_0000,
    0x8003_0000,
    0x8003_0000,
    0x8000_0000,
];
/// MUX_0_CSC: SELCTL = PLL_PHI0, CLK_SW.
const MUX_0_PLL_PHI0: u32 = (0b1000 << 24) | (1 << 2);
/// MUX_0_CSC.CLK_SW and MUX_0_CSS.SWIP.
const CLOCK_SWITCH: u32 = 1 << 2;
const SWITCH_IN_PROGRESS: u32 = 1 << 16;
/// MUX_0_CSS: SELSTAT = PLL_PHI0 and SWTRG = 001b, a switch that succeeded.
const SWITCHED_TO_PLL: u32 = (0b1000 << 24) | (0b001 << 17);
const SWITCH_STATUS_MASK: u32 = (0xF << 24) | (0b111 << 17);
/// The trigger control word of the dividers: HHEN and TCTL, a common update.
const DIVIDER_TRIGGER: u32 = 0x8000_0001;
/// A divider word with DE and a ratio of one.
const DIVIDE_BY_ONE: u32 = 0x8000_0000;

const STM0: usize = 0x4027_4000;
const STM0_CR: Register<u32> = reg::<STM0, 0x00>();
const STM0_CNT: Register<u32> = reg::<STM0, 0x04>();
const STM0_CCR0: Register<u32> = reg::<STM0, 0x10>();
const STM0_CIR0: Register<u32> = reg::<STM0, 0x14>();
const STM0_CMP0: Register<u32> = reg::<STM0, 0x18>();
/// STM_CR: the prescaler 48 (CPS = 47), which gives 1 MHz from FIRC, and TEN.
const STM_1MHZ: u32 = (47 << 8) | 1;

const XRDC: usize = 0x4027_8000;
const XRDC_CR: Register<u32> = reg::<XRDC, 0x00>();
/// XRDC_CR: LK1 and GVLD.
const XRDC_ENABLE_LOCKED: u32 = (1 << 30) | 1;
/// MDA_W0 of each master domain assignment controller, 0 to 9 (section 19.8.3).
const XRDC_MDA: RegisterArray<u32> = RegisterArray::new::<Areas, XRDC, 0x800, 0x20, 10>();
/// PDAC_W0 and PDAC_W1 of each peripheral slot, 0 to 347.
const XRDC_PDAC_W0: RegisterArray<u32> = RegisterArray::new::<Areas, XRDC, 0x1000, 8, 348>();
const XRDC_PDAC_W1: RegisterArray<u32> = RegisterArray::new::<Areas, XRDC, 0x1004, 8, 348>();
/// MRGD_W0 to MRGD_W3 of each memory region descriptor, 0 to 95.
const XRDC_MRGD: [RegisterArray<u32>; 4] = [
    RegisterArray::new::<Areas, XRDC, 0x2000, 0x20, 96>(),
    RegisterArray::new::<Areas, XRDC, 0x2004, 0x20, 96>(),
    RegisterArray::new::<Areas, XRDC, 0x2008, 0x20, 96>(),
    RegisterArray::new::<Areas, XRDC, 0x200C, 0x20, 96>(),
];
/// The MDAC of each initiator: CM7_0, CM7_1 and CM7_2 are cores; the eDMA, the Ethernet MAC (GMAC0,
/// the bus master `eth` of the family) and the SD host controller are DMA masters (section 19.1.1,
/// Table 73).
const MDAC_CM7_0: usize = 0;
const MDAC_EDMA: usize = 1;
const MDAC_CM7_1: usize = 4;
const MDAC_ETH: usize = 5;
const MDAC_CM7_2: usize = 6;
const MDAC_USDHC: usize = 7;
/// The first descriptor index of each memory region controller (section 19.8.3.17).
const FIRST_FLASH_DESCRIPTOR: usize = 0;
const FIRST_SRAM01_DESCRIPTOR: usize = 16;
const FIRST_SRAM2_DESCRIPTOR: usize = 48;
/// The peripherals that the kernel itself uses, each opened to domain 0 (SPH-CHIP-S32K3-013): SIUL2,
/// MSCM, STM_0, MC_ME, MC_CGM, PLL, FXOSC, PMC, FIRC, DCM, MC_RGM, SWT_0, XRDC, the flash
/// controller, ERM_0 and ERM_1, which the steps of the corrected errors read (SPH-CHIP-S32K3-025),
/// and the clock monitors, which the step of the clock monitors reads (SPH-CHIP-S32K3-046).
const KERNEL_PERIPHERALS: [u32; 17] = [
    0x402B_C000,
    0x4025_C000,
    0x4000_C000,
    0x4029_0000,
    0x4026_0000,
    0x4027_4000,
    0x402D_C000,
    0x402D_8000,
    0x402E_0000,
    0x402D_4000,
    0x402E_8000,
    0x402D_0000,
    0x402A_C000,
    0x4028_C000,
    0x4027_0000,
    0x4027_8000,
    0x4026_8000,
];

/// The bound of each wait for a status of the hardware. A status that does not come gives the safe
/// state, through the caller.
const WAIT_BOUND: u32 = 100_000;

/// Waits a bounded time until `(register.read() & mask) == value`. Gives false when the status does
/// not come within the bound.
fn wait_for(register: Register<u32>, mask: u32, value: u32) -> bool {
    for _ in 0..WAIT_BOUND {
        if register.read() & mask == value {
            return true;
        }
    }
    false
}

/// Enables the clock of each block of `requests` in its partition through MC_ME, and waits until
/// the update completes. Gives false when it does not, or when a request names no clock gate
/// (SPH-CHIP-S32K3-007).
fn enable_clocks(requests: &[(u32, u32)]) -> bool {
    let mut partition = 1_u32;
    for (part, request) in requests {
        partition = *part;
        let word = request.checked_div(32).unwrap_or(0);
        let bit = 1_u32
            .checked_shl(request.checked_rem(32).unwrap_or(0))
            .unwrap_or(0);
        let Some(clken) = clock_enable(*part, word) else {
            return false;
        };
        clken.modify(0, bit);
    }
    let Some(update) = element(PRTN_PUPD, partition) else {
        return false;
    };
    update.write(1);
    MC_ME_CTL_KEY.write(KEY);
    MC_ME_CTL_KEY.write(INVERTED_KEY);
    wait_for(update, 1, 0)
}

/// Gives the register at `index` of `array`, or `None` for an index past its count.
fn element<W: hs_sophron_register::Width>(
    array: RegisterArray<W>,
    index: u32,
) -> Option<Register<W>> {
    let Ok(index) = usize::try_from(index) else {
        return None;
    };
    array.get(index)
}

/// Gives `PRTNn_COFBw_CLKEN` of partition `partition` and word `word`, or `None` for a partition or
/// a word that MC_ME does not have.
fn clock_enable(partition: u32, word: u32) -> Option<Register<u32>> {
    let Ok(partition) = usize::try_from(partition) else {
        return None;
    };
    let Some(words) = PRTN_CLKEN.get(partition) else {
        return None;
    };
    element(*words, word)
}

/// Drives each controlled pin to its inactive level, and then makes it an output with its pull
/// (SPH-CHIP-S32K3-008). The level is set before the pin becomes an output.
fn pins_inactive(pins: &[ControlledPin]) {
    for controlled in pins {
        if let Some(level) = element(SIUL2_GPDO, controlled.pin ^ 3) {
            level.write(u8::from(controlled.high));
        }
        if let Some(mscr) = element(SIUL2_MSCR, controlled.pin) {
            mscr.write(controlled.mscr);
        }
    }
}

/// Starts the crystal, runs the PLL at 960 MHz, sets the flash wait states and the dividers, and then
/// switches the system clock to PLL_PHI0 at 240 MHz (SPH-CHIP-S32K3-004). Gives false when a step
/// does not complete.
fn configure_clocks(crystal_hz: u32) -> bool {
    let Some(multiplier) = multiplier(crystal_hz) else {
        return false;
    };
    if !enable_clocks(&[REQ_PLL]) {
        return false;
    }
    FXOSC_CTRL.write(FXOSC_CRYSTAL_ON);
    if !wait_for(FXOSC_STAT, FXOSC_STABLE, FXOSC_STABLE) {
        return false;
    }
    PLL_PLLODIV0.write(0);
    PLL_PLLODIV1.write(0);
    PLL_PLLCR.write(PLL_POWER_DOWN);
    PLL_PLLDV.write(PLLDV_ODIV2_RDIV | multiplier);
    PLL_PLLFD.write(0);
    PLL_PLLFM.write(PLLFM_NO_SPREAD);
    PLL_PLLODIV0.write(PLLODIV0_240MHZ);
    PLL_PLLODIV1.write(PLLODIV1_480MHZ);
    PLL_PLLCR.write(0);
    if !wait_for(PLL_PLLSR, PLL_LOCK, PLL_LOCK) {
        return false;
    }
    FLASH_CTL.write(FLASH_WAIT_STATES_240MHZ);
    if !set_dividers() {
        return false;
    }
    switch_to_pll()
}

/// Sets the dividers of mux 0 for 240 MHz in one common update. On FIRC they give 48, 24 and 12 MHz,
/// which are in range, so they are set before the switch.
fn set_dividers() -> bool {
    MUX_0_DIV_TRIG_CTRL.write(DIVIDER_TRIGGER);
    if !wait_for(MUX_0_DIV_UPD_STAT, 1, 0) {
        return false;
    }
    for (register, divider) in MUX_0_DC.into_iter().zip(MUX_0_DIVIDERS) {
        register.write(divider);
    }
    MUX_0_DIV_TRIG.write(1);
    wait_for(MUX_0_DIV_UPD_STAT, 1, 0)
}

/// Switches mux 0 to PLL_PHI0, and gives true when the switch succeeded.
fn switch_to_pll() -> bool {
    if !wait_for(MUX_0_CSS, SWITCH_IN_PROGRESS, 0) {
        return false;
    }
    MUX_0_CSC.write(MUX_0_PLL_PHI0);
    let switched =
        wait_for(MUX_0_CSC, CLOCK_SWITCH, 0) && wait_for(MUX_0_CSS, SWITCH_IN_PROGRESS, 0);
    switched && MUX_0_CSS.read() & SWITCH_STATUS_MASK == SWITCHED_TO_PLL
}

/// Gives STM_0 its clock, the divider of mux 1 at one, and starts it at 1 MHz from FIRC
/// (SPH-CHIP-S32K3-005). The divider is off after reset, and a counter with no clock does not count.
fn start_time_base() -> bool {
    if !enable_clocks(&[REQ_STM0, REQ_MSCM]) {
        return false;
    }
    MUX_1_DC_0.write(DIVIDE_BY_ONE);
    if !wait_for(MUX_1_DIV_UPD_STAT, 1, 0) {
        return false;
    }
    STM0_CCR0.write(0);
    STM0_CIR0.write(1);
    STM0_CNT.write(0);
    STM0_CR.write(STM_1MHZ);
    true
}

/// The first code after the stack of the reset handler: the controlled pins inactive, the identity
/// of the chip, the clocks and the time base (SPH-CHIP-S32K3-008, SPH-PORT-099, SPH-CHIP-S32K3-004,
/// SPH-CHIP-S32K3-005). A step that does not complete gives the safe state. The start-up RAM test
/// follows, with [`start_up`].
pub fn reset<P: Processor>(controlled: &[ControlledPin], crystal_hz: u32) {
    reset_sequence(&mut TargetReset::<P> {
        controlled,
        crystal_hz,
        processor: PhantomData,
    });
}

/// The start-up test of the chip layer, after [`reset`] and before the reset code copies the kernel
/// data (SPH-STK-054): March C- over each word of the DTCM and of the SRAM, with the stack of the
/// reset handler at `stack_top` (SPH-PORT-085). The first element writes each double word of the
/// SRAM with a 64-bit store before any read, which initialises its ECC (SPH-CHIP-S32K3-003). `K`
/// continues the reset, or commands the safe state on a failure.
pub fn start_up<P: Processor, K: AfterRamTest>(stack_top: u32) -> ! {
    start_up_ram_test::<P, S32k3Ram, K>(stack_top)
}

/// The RAM of the start-up test: 32-bit words of the DTCM, and 64-bit words of the SRAM.
struct S32k3Ram;

impl RamPlan for S32k3Ram {
    fn test(pass: RamPass, window: Ram) -> Result<(), RamFault> {
        let words = test_rams(&TESTED_WORDS, window, pass, &mut Word32);
        let Ok(()) = words else {
            return words;
        };
        test_rams(&TESTED_DOUBLES, window, pass, &mut Word64)
    }
}

/// The 32-bit access of a word of the DTCM, which takes 32-bit writes (section 20.6).
struct Word32;

impl RamAccess for Word32 {
    const WIDTH: u32 = 4;
    const ONES: u64 = 0xFFFF_FFFF;

    fn write(&mut self, address: u32, ones: bool) {
        let value = if ones { u32::MAX } else { 0 };
        // SAFETY: the start-up test gives an aligned word of the DTCM, which the memory preparation
        // initialised. No Rust value lives in the word: the kernel data is not yet copied, and the
        // stack of the test is outside the part that the pass tests.
        unsafe { ram_word::<u32>(address).write_volatile(value) }
    }

    fn read(&mut self, address: u32) -> u64 {
        // SAFETY: as for `write`.
        u64::from(unsafe { ram_word::<u32>(address).read_volatile() })
    }
}

/// The 64-bit access of a double word of the SRAM: one store writes the double word and its ECC
/// code, with no read-modify-write (section 20.7).
struct Word64;

impl RamAccess for Word64 {
    const WIDTH: u32 = 8;
    const ONES: u64 = u64::MAX;

    fn write(&mut self, address: u32, ones: bool) {
        let value = if ones { u64::MAX } else { 0 };
        // SAFETY: the start-up test gives an 8-byte aligned double word of the SRAM, which holds no
        // Rust value before the first task. March C- writes each double word before it reads it.
        unsafe { ram_word::<u64>(address).write_volatile(value) }
    }

    fn read(&mut self, address: u32) -> u64 {
        // SAFETY: as for `write`; the first element of March C- wrote the double word.
        unsafe { ram_word::<u64>(address).read_volatile() }
    }
}

/// The word of the tested RAM at `address`.
fn ram_word<T>(address: u32) -> *mut T {
    core::ptr::with_exposed_provenance_mut(usize::try_from(address).unwrap_or(0))
}

/// The register access of each step of the reset handler, in the order of [`reset_sequence`].
struct TargetReset<'board, P: Processor> {
    controlled: &'board [ControlledPin],
    crystal_hz: u32,
    processor: PhantomData<P>,
}

impl<P: Processor> ResetSteps for TargetReset<'_, P> {
    fn pins_inactive(&mut self) {
        pins_inactive(self.controlled);
    }

    fn identity_holds(&mut self) -> bool {
        is_s32k358(P::identity(), SIUL2_MIDR1.read())
    }

    fn start_clocks(&mut self) -> bool {
        configure_clocks(self.crystal_hz) && start_time_base()
    }

    /// No task region holds a secret before the first task, so no region is cleared (SPH-PORT-100).
    fn enter_safe_state(&mut self) {
        enter_safe_state(self.controlled, &[]);
    }
}

/// The routing registers of MSCM, which take 16-bit accesses only (SPH-CHIP-S32K3-006).
struct Mscm;

impl RoutingWrites for Mscm {
    fn route(&mut self, irq: u8, value: u16) {
        if let Some(register) = MSCM_IRSPRC.get(usize::from(irq)) {
            register.write(value);
        }
    }
}

/// Enables the clock of each peripheral of the tasks, and gives each of its pins its function
/// (SPH-CHIP-S32K3-007). The GMAC gets RMII before its clock and its RMII clocks after its pins
/// (SPH-CHIP-S32K3-018, SPH-CHIP-S32K3-019).
fn prepare_peripheral(peripheral: &TaskPeripheral) -> bool {
    if peripheral.ethernet {
        DCMRWF1_R.write(rmii_selected(DCMRWF1_R.read()));
    }
    let gate = (peripheral.clock.partition, peripheral.clock.request);
    if !enable_clocks(&[gate]) {
        return false;
    }
    for function in peripheral.pins {
        if let Some((imcr, source)) = function.input {
            if let Some(selector) = element(SIUL2_IMCR, imcr) {
                selector.write(source);
            }
        }
        if let Some(mscr) = element(SIUL2_MSCR, function.pin) {
            mscr.write(function.mscr);
        }
    }
    if let Some(divider) = peripheral.rmii_divider {
        start_rmii_clocks(divider);
    }
    true
}

/// Sets the divider of mux 9 to one on its reset source, and switches mux 7 and mux 8 to the RMII
/// clock of the `REF_CLK` pin with `divider` (SPH-CHIP-S32K3-019). A mux whose switch does not
/// succeed stays on its reset source, and the start continues: the software reset of the driver
/// then does not end, and the network task reports it (SPH-CHIP-S32K3-020).
fn start_rmii_clocks(divider: u32) {
    set_mux_divider(MUX_9, MUX_DC_BY_ONE);
    for mux in [MUX_7, MUX_8] {
        if switch_to_rmii(mux) {
            set_mux_divider(mux, divider);
        }
    }
}

/// Writes the divider word of a mux, and waits a bounded time for its update.
fn set_mux_divider(mux: Mux, word: u32) {
    mux.dc_0.write(word);
    let _ = wait_for(mux.div_upd_stat, 1, 0);
}

/// Requests a switch of a mux to source 24, and gives true when it succeeded. A mux switches only
/// to a clock that runs (section 25.5.44).
fn switch_to_rmii(mux: Mux) -> bool {
    if !wait_for(mux.css, SWITCH_IN_PROGRESS, 0) {
        return false;
    }
    mux.csc.write(MUX_CSC_RMII);
    let ended = wait_for(mux.csc, CLOCK_SWITCH, 0) && wait_for(mux.css, SWITCH_IN_PROGRESS, 0);
    ended && switched_to_rmii(mux.css.read())
}

/// Gives the first descriptor index of a memory region controller.
fn first_descriptor(controller: Controller) -> usize {
    if let Controller::Sram01 = controller {
        return FIRST_SRAM01_DESCRIPTOR;
    }
    if let Controller::Sram2Tcm = controller {
        return FIRST_SRAM2_DESCRIPTOR;
    }
    FIRST_FLASH_DESCRIPTOR
}

/// Writes and locks each memory region descriptor of the plan, W3 last, and gives true when each
/// reads back (SPH-CHIP-S32K3-012, SPH-CHIP-S32K3-014).
fn write_regions(plan: &Plan) -> bool {
    let mut next = [0_usize; 3];
    let mut good = true;
    for region in plan.regions.iter().take(plan.count) {
        let slot = controller_slot(region.controller);
        let Some(used) = next.get_mut(slot) else {
            return false;
        };
        let descriptor = first_descriptor(region.controller).saturating_add(*used);
        *used = used.saturating_add(1);
        let [mrgd0, mrgd1, mrgd2, mrgd3] = XRDC_MRGD;
        let (Some(w0), Some(w1), Some(w2), Some(w3)) = (
            mrgd0.get(descriptor),
            mrgd1.get(descriptor),
            mrgd2.get(descriptor),
            mrgd3.get(descriptor),
        ) else {
            return false;
        };
        let [v0, v1, v2, v3] = region_words(region);
        w0.write(v0);
        w1.write(v1);
        w2.write(v2);
        w3.write(v3);
        good &= w2.read() == v2 && w3.read() & VALID_LOCKED == VALID_LOCKED;
    }
    good
}

fn controller_slot(controller: Controller) -> usize {
    if let Controller::Sram01 = controller {
        return 1;
    }
    if let Controller::Sram2Tcm = controller {
        return 2;
    }
    0
}

/// Opens the peripheral at `base` to domain 0 only, and locks its slot. Gives true when it reads
/// back, and for a slot of the boot ROM, which the layer does not write (SPH-CHIP-S32K3-013).
fn open_peripheral(base: u32) -> bool {
    let Some(slot) = peripheral_slot(base) else {
        return false;
    };
    if !writable_slot(slot) {
        return true;
    }
    let (Some(w0), Some(w1)) = (element(XRDC_PDAC_W0, slot), element(XRDC_PDAC_W1, slot)) else {
        return false;
    };
    w0.write(access_word(Domain::Cores));
    w1.write(VALID_LOCKED);
    w0.read() == access_word(Domain::Cores)
}

/// Assigns each initiator its domain and locks it (SPH-CHIP-S32K3-011).
fn assign_domains() -> bool {
    let assignments = [
        (MDAC_CM7_0, core_assignment(Domain::Cores)),
        (MDAC_CM7_1, core_assignment(Domain::Cores)),
        (MDAC_CM7_2, core_assignment(Domain::Cores)),
        (MDAC_EDMA, dma_assignment(Domain::Dma)),
        (MDAC_ETH, dma_assignment(Domain::Peripheral)),
        (MDAC_USDHC, dma_assignment(Domain::Peripheral)),
    ];
    let mut good = true;
    for (mdac, word) in assignments {
        let Some(register) = XRDC_MDA.get(mdac) else {
            return false;
        };
        register.write(word);
        good &= register.read() == word;
    }
    good
}

/// Configures, locks and enables the XRDC for the DMA buffers of the system and the peripherals of
/// the tasks and the kernel (SPH-CHIP-S32K3-011 to SPH-CHIP-S32K3-014). Gives false when the plan
/// does not fit or a value does not read back.
fn configure_xrdc(buffers: &[Buffer], regions: &[RegionEntry]) -> bool {
    let Ok(plan) = plan(buffers) else {
        return false;
    };
    let mut good = assign_domains() && write_regions(&plan);
    for base in KERNEL_PERIPHERALS {
        good &= open_peripheral(base);
    }
    for region in regions {
        if region.attributes & REGION_DEVICE != 0 {
            good &= open_peripheral(region.base);
        }
    }
    if !good {
        return false;
    }
    XRDC_CR.write(XRDC_ENABLE_LOCKED);
    XRDC_CR.read() & XRDC_ENABLE_LOCKED == XRDC_ENABLE_LOCKED
}

/// Writes zero to one byte of a secret region in the safe state (SPH-PORT-100).
fn zero_secret_byte(address: u32) {
    let byte = core::ptr::with_exposed_provenance_mut::<u8>(usize::try_from(address).unwrap_or(0));
    // SAFETY: the address is in a secret region of the image table, which `secret_region_valid`
    // accepted: writable task memory, no device, no shared buffer, not past the end of the address
    // space. No task runs in the safe state, and no Rust reference points into task memory.
    unsafe { byte.write_volatile(0) }
}

/// The steps of the safe state of the S32K358: the controlled pins inactive, the software
/// notification to the FCCU, then the secret regions zero (SPH-PORT-100).
struct ChipSafeState<'board> {
    controlled: &'board [ControlledPin],
}

impl SafeStateSteps for ChipSafeState<'_> {
    /// Drives the controlled pins inactive, then raises NCF\[7\] through FCCU_SW_NCF0, so that EOUT
    /// signals the safe state when the alarm timeout ends (SPH-CHIP-S32K3-043). The notification
    /// comes before the secret regions, whose clear can take long.
    fn outputs_inactive(&mut self) {
        pins_inactive(self.controlled);
        DCMRWF1_R.write(with_software_notification(DCMRWF1_R.read()));
    }

    fn zero_byte(&mut self, address: u32) {
        zero_secret_byte(address);
    }
}

/// The safe state: the controlled pins inactive, each byte of each region of `secrets` zero
/// (SPH-PORT-100), the alarm disarmed, the safe-state word written, and the core stopped. The caller
/// disables interrupts. The safe state commands no reset, because the boot ROM enters its recovery
/// sequence after more than eight resets (SPH-CHIP-S32K3-009, SPH-CHIP-S32K3-010).
pub fn enter_safe_state(controlled: &[ControlledPin], secrets: &[RegionEntry]) -> ! {
    apply_safe_state(&mut ChipSafeState { controlled }, secrets);
    STM0_CCR0.write(0);
    SOPHRON_SAFE_STATE.store(SAFE_STATE_ENTERED, Ordering::SeqCst);
    // HA-ALLOW(HA-BOUNDED-LOOP): the safe state does not end; a reset of the processor ends it.
    loop {
        core::hint::spin_loop();
    }
}

/// Reads a value of type `T` from the program flash at `address`. A `usize` holds each `u32` on the
/// target, so the conversion does not fail.
fn read_flash<T: Copy>(address: u32) -> T {
    let flash = usize::try_from(address).unwrap_or(FLASH_ORIGIN);
    let pointer = core::ptr::with_exposed_provenance::<T>(flash);
    // SAFETY: the caller gives an address in the program flash, which `in_flash` accepted, aligned for
    // `T`. The flash holds no Rust value that changes while the kernel runs, and a read of it has no
    // side effect.
    unsafe { pointer.read_volatile() }
}

/// The first address of the program flash, as a `usize`.
const FLASH_ORIGIN: usize = 0x0040_0000;

/// Computes the CRC-32C of the `length` bytes of program flash from `start` with the CRC module, or
/// gives `None` for a range that is empty or not in the program flash, or when the clock of the
/// module does not start (SPH-CHIP-S32K3-029). The sequence of section 58.3.2.2: CTRL with TCRC and
/// the transposes, GPOLY, WAS and the seed, WAS clear, the data, then the read of DATA after two
/// clocks; the read of CTRL after the last write gives the two clocks.
fn crc_module_crc32c(start: u32, length: u32) -> Option<u32> {
    let usable = in_flash(start, length) && enable_clocks(&[REQ_CRC]);
    if !usable {
        return None;
    }
    CRC_CTRL.write(CTRL_CRC32C);
    CRC_GPOLY.write(CRC_POLYNOMIAL);
    CRC_CTRL.write(CTRL_CRC32C | CTRL_WAS);
    CRC_DATA.write(CRC_SEED);
    CRC_CTRL.write(CTRL_CRC32C);
    let writes = unit_writes(start, length);
    let mut address = start;
    for _ in 0..writes.head {
        CRC_DATA_LL.write(read_flash::<u8>(address));
        address = address.wrapping_add(1);
    }
    for _ in 0..writes.words {
        CRC_DATA.write(data_word(read_flash::<u32>(address)));
        address = address.wrapping_add(4);
    }
    for _ in 0..writes.tail {
        CRC_DATA_LL.write(read_flash::<u8>(address));
        address = address.wrapping_add(1);
    }
    let _ = CRC_CTRL.read();
    Some(CRC_DATA.read())
}

/// Waits a bounded time until CTRL.OPS is not In progress, and gives true when it reads Successful.
fn operation_succeeded() -> bool {
    for _ in 0..WAIT_BOUND {
        let ops = FCCU_CTRL_R.read() & OPS_MASK;
        if ops != OPS_IN_PROGRESS {
            return ops == OPS_SUCCESSFUL;
        }
    }
    false
}

/// Gives the register of the FCCU at `offset`, or `None` for an offset past EOUT_SIG_EN0.
fn fccu_register(offset: usize) -> Option<Register<u32>> {
    let Some(index) = offset.checked_div(4) else {
        return None;
    };
    FCCU_REGISTERS.get(index)
}

/// Clears the status of FCCU channel `channel`: the key of NCFK, then NCF_S0 as the next access
/// (section 52.3.6.2.3). The FCCU runs OP12, and then returns from ALARM to NORMAL. Gives true when
/// it does within a bounded wait.
fn clear_fccu_status(channel: u32) -> bool {
    FCCU_NCFK_R.write(KEY_NCF_STATUS);
    FCCU_NCF_S0_R.write(1_u32.checked_shl(channel).unwrap_or(0));
    let _ = operation_succeeded();
    wait_for(FCCU_STAT_R, STATUS_MASK, STATUS_NORMAL)
}

/// The register access of each step of the configuration of the FCCU, in the order of
/// [`configure_fccu`] (section 52.3.6 and 52.5). `P` gives the injected read of the ECC tests
/// (SPH-ARCH-V7M-022).
struct Fccu<P>(PhantomData<P>);

impl<P: InjectedRead> FccuSteps for Fccu<P> {
    fn unlock(&mut self) {
        FCCU_TRANS_LOCK_R.write(TRANS_UNLOCK);
    }

    fn status(&mut self) -> u32 {
        FCCU_STAT_R.read()
    }

    /// Runs an operation as section 52.3.6.3.3 states: the key and CTRL in consecutive 32-bit writes,
    /// with no read-modify-write.
    fn run(&mut self, key: u32, op: u32) -> bool {
        let _ = operation_succeeded();
        FCCU_CTRLK_R.write(key);
        FCCU_CTRL_R.write(op);
        operation_succeeded()
    }

    /// Clears the status of each enabled channel that a disabled channel latched, deactivates the
    /// EOUT signals, then writes each register of [`FCCU_CONFIGURATION`] in its order: CFG first,
    /// which activates the EOUT signals with opposite levels (section 52.3.5), and NCF_E0 last, so
    /// that no channel is enabled with a part of its reaction (section 52.5.2.3).
    fn write_configuration(&mut self) {
        FCCU_NCFK_R.write(KEY_NCF_STATUS);
        FCCU_NCF_S0_R.write(NCF_CHANNELS);
        let _ = operation_succeeded();
        if let Some(cfg) = fccu_register(FCCU_CFG) {
            cfg.write(CFG_INACTIVE);
        }
        for (offset, value) in FCCU_CONFIGURATION {
            if let Some(register) = fccu_register(offset) {
                register.write(value);
            }
        }
    }

    fn clear_status(&mut self, channel: u32) -> bool {
        clear_fccu_status(channel)
    }

    /// Writes the channel to NCFF, which injects a fake fault at the root of the channel (section
    /// 52.7.1.19), and waits for the ALARM state.
    fn inject(&mut self, channel: u32) -> bool {
        FCCU_NCFF_R.write(channel);
        wait_for(FCCU_STAT_R, STATUS_MASK, STATUS_ALARM)
    }

    /// Runs the injection tests (SPH-PORT-113): the lockstep comparator, the ECC of each SRAM, of
    /// the ITCM and of the D0TCM and D1TCM, then the enable of the end-to-end EDC checks, which must
    /// give no report, the interconnect tests, and the software notification. The first test that
    /// fails ends the tests and records its number.
    fn test_mechanisms(&mut self) -> bool {
        let steps = &mut Injection::<P>(PhantomData);
        let eims = check(CHECK_EIM_CLOCK, enable_clocks(&REQ_EIM));
        let lockstep = eims && check(CHECK_LOCKSTEP_COMPARATOR, test_lockstep(steps));
        let sram = lockstep && check(CHECK_SRAM_ECC, test_each_ecc(steps, &SRAM_TARGETS));
        let itcm = sram && check(CHECK_ITCM_ECC, test_ecc(steps, &ITCM_TARGET));
        let dtcm = itcm && check(CHECK_DTCM_ECC, test_dtcm(steps));
        let enabled = dtcm && check(CHECK_INTERCONNECT_ENABLE, enable_interconnect_checks(steps));
        let interconnect = enabled && check(CHECK_INTERCONNECT, test_interconnect(steps));
        interconnect
            && check(
                CHECK_SOFTWARE_NOTIFICATION,
                test_software_notification(steps),
            )
    }

    fn lock(&mut self) {
        FCCU_PERMNT_LOCK_R.write(PERMANENT_LOCK);
    }

    /// Reads each register of [`FCCU_CONFIGURATION`] (SPH-CHIP-S32K3-032).
    fn configuration_holds(&mut self) -> bool {
        let mut holds = true;
        for (offset, value) in FCCU_CONFIGURATION {
            let Some(register) = fccu_register(offset) else {
                return check(CHECK_FCCU_READ_BACK, false);
            };
            holds &= register.read() == value;
        }
        check(CHECK_FCCU_READ_BACK, holds)
    }
}

/// Tests each ECC of `targets`, in their order, and gives true when each passes. The first that fails
/// ends the tests.
fn test_each_ecc<S: InjectionSteps>(steps: &mut S, targets: &[EccTarget]) -> bool {
    for target in targets {
        if !test_ecc(steps, target) {
            return false;
        }
    }
    true
}

/// Tests the ECC of the D0TCM and the D1TCM with the pair of test words that the kernel reserves in
/// the DTCM (SPH-CHIP-S32K3-036). Gives false when the words are not in the DTCM, where the channels
/// of the test do not reach them.
fn test_dtcm<S: InjectionSteps>(steps: &mut S) -> bool {
    let pair = tcm_test_words();
    let in_dtcm = pair >= DTCM_START && pair.saturating_add(8) <= DTCM_END;
    in_dtcm && test_each_ecc(steps, &dtcm_targets(pair))
}

/// Tests each gasket monitor and each XBIC instance on a path of core 0 (SPH-CHIP-S32K3-038). The
/// first that fails ends the tests.
fn test_interconnect<S: InjectionSteps>(steps: &mut S) -> bool {
    for gasket in &GASKET_TARGETS {
        if !test_gasket(steps, gasket) {
            return false;
        }
    }
    for xbic in &XBIC_TARGETS {
        if !test_xbic(steps, xbic) {
            return false;
        }
    }
    true
}

/// Enables the end-to-end EDC checks of each path of the S32K358, reads both registers back, and
/// tells whether they hold and whether NCF\[1\] stays quiet after the enable (SPH-CHIP-S32K3-037).
fn enable_interconnect_checks<S: InjectionSteps>(steps: &mut S) -> bool {
    MSCM_ENEDC.write(ENEDC_VALUE);
    MSCM_ENEDC1.write(ENEDC1_VALUE);
    let holds = interconnect_checks_hold(MSCM_ENEDC.read(), MSCM_ENEDC1.read());
    holds && steps.ncf_quiet(crate::injection::NCF_INTERCONNECT)
}

/// The pair of test words of the ECC test of the DTCM: one word in the D0TCM and one in the D1TCM.
/// The kernel data is in the DTCM, so the pair is there. No code reads it but the test.
#[repr(C, align(8))]
struct TcmTestWords([AtomicU32; 2]);

static TCM_TEST_WORDS: TcmTestWords = TcmTestWords([AtomicU32::new(0), AtomicU32::new(0)]);

/// Gives the address of [`TCM_TEST_WORDS`]. A `u32` holds each address of the target.
fn tcm_test_words() -> u32 {
    let address = core::ptr::from_ref(&TCM_TEST_WORDS).expose_provenance();
    u32::try_from(address).unwrap_or(0)
}

/// Gives the index of the EIM at `eim` in [`EIM_REGISTERS`], or `None` for another base.
fn eim_index(eim: usize) -> Option<usize> {
    if eim == EIM_0 {
        return Some(0);
    }
    if eim == EIM_2 {
        return Some(1);
    }
    None
}

/// Gives the register at `offset` of the EIM at `eim`.
fn eim_register(eim: usize, offset: usize) -> Option<Register<u32>> {
    let (Some(index), Some(word)) = (eim_index(eim), offset.checked_div(4)) else {
        return None;
    };
    let Some(registers) = EIM_REGISTERS.get(index) else {
        return None;
    };
    registers.get(word)
}

/// The register access of the injection tests (SPH-PORT-113). `P` gives the injected read
/// (SPH-ARCH-V7M-022).
struct Injection<P>(PhantomData<P>);

impl<P: InjectedRead> InjectionSteps for Injection<P> {
    /// Writes a test word of a test that writes it, and no other word. The test then reads no
    /// pattern from a refused word, and fails.
    fn write_word(&mut self, address: u32, value: u32) {
        if !is_written_test_word(address, tcm_test_words()) {
            return;
        }
        let word =
            core::ptr::with_exposed_provenance_mut::<u32>(usize::try_from(address).unwrap_or(0));
        // SAFETY: `is_written_test_word` confirmed that the address is the first double word of an
        // SRAM, which holds no value before the first task, or a word of `TCM_TEST_WORDS`, which only
        // the test reads. Each is aligned and initialised.
        unsafe { word.write_volatile(value) }
    }

    fn write_descriptor(&mut self, eim: usize, channel: u8, word: u8, value: u32) {
        let Some(offset) = descriptor_offset(channel, word) else {
            return;
        };
        if let Some(register) = eim_register(eim, offset) {
            register.write(value);
        }
    }

    fn enable_channel(&mut self, eim: usize, channel: u8) {
        if let Some(register) = eim_register(eim, EICHEN) {
            register.write(channel_enable(channel));
        }
    }

    fn set_injection(&mut self, eim: usize, on: bool) {
        if let Some(register) = eim_register(eim, EIMCR) {
            register.write(if on { EIMCR_GEIEN } else { 0 });
        }
    }

    fn read_injected(&mut self, eim: usize, address: u32) -> u32 {
        let control = u32::try_from(eim).unwrap_or(0);
        P::injected_read(
            WordWrite {
                address: control,
                value: EIMCR_GEIEN,
            },
            address,
            WordWrite {
                address: control,
                value: 0,
            },
        )
    }

    fn disable_channels(&mut self, eim: usize) {
        if let Some(register) = eim_register(eim, EICHEN) {
            register.write(0);
        }
    }

    fn take_corrected(&mut self, erm: usize, channel: u8) -> u32 {
        let (index, single, _) = erm_bits(channel);
        let mut corrected = 0;
        if let Some(count) = erm_register(erm, erm_count_offset(channel)) {
            corrected = erm_corrected(count.read());
            count.write(0);
        }
        let Some(offset) = ERM_SR.get(index) else {
            return corrected;
        };
        if let Some(status) = erm_register(erm, *offset) {
            status.write(single);
        }
        corrected
    }

    fn take_non_correctable(&mut self, erm: usize, channel: u8) -> bool {
        let (index, _, multi) = erm_bits(channel);
        let Some(sr) = ERM_SR.get(index) else {
            return false;
        };
        let Some(register) = erm_register(erm, *sr) else {
            return false;
        };
        let seen = wait_for(register, multi, multi);
        register.write(multi);
        seen
    }

    fn ncf_raised(&mut self, ncf: u32) -> bool {
        let bit = 1_u32.checked_shl(ncf).unwrap_or(0);
        wait_for(FCCU_NCF_S0_R, bit, bit)
    }

    fn ncf_quiet(&mut self, ncf: u32) -> bool {
        let bit = 1_u32.checked_shl(ncf).unwrap_or(0);
        for _ in 0..QUIET_READS {
            if FCCU_NCF_S0_R.read() & bit != 0 {
                return false;
            }
        }
        true
    }

    fn clear_ncf(&mut self, ncf: u32) -> bool {
        clear_fccu_status(ncf)
    }

    fn set_xbic_injection(&mut self, xbic: usize, eir: u32) {
        for (base, register) in XBIC_EIRS {
            if base == xbic {
                register.write(eir);
            }
        }
    }

    fn clear_xbic_status(&mut self, xbic: usize) -> bool {
        for (base, register) in XBIC_ESRS {
            if base == xbic {
                register.write(XBIC_ESR_VLD);
                return register.read() & XBIC_ESR_VLD == 0;
            }
        }
        false
    }

    /// Reads a word of the SRAM, or CR0 of ERM_1 at the base of ERM_1, the register on AIPS_0 that
    /// the test of XBIC_1 reads. Each other address gives zero, which no test expects.
    fn read_word(&mut self, address: u32) -> u32 {
        if address == ERM_1_BASE {
            let Some(control) = erm_register(1, 0) else {
                return 0;
            };
            return control.read();
        }
        if !(SRAM_START..SRAM_END).contains(&address) {
            return 0;
        }
        let word = core::ptr::with_exposed_provenance::<u32>(usize::try_from(address).unwrap_or(0));
        // SAFETY: the address is a word of the SRAM that a test of `crate::injection` reads: the
        // first double word of an SRAM, which holds no value before the first task. It is aligned,
        // and the start-up RAM test initialised it.
        unsafe { word.read_volatile() }
    }

    fn set_software_notification(&mut self, on: bool) {
        let value = DCMRWF1_R.read();
        DCMRWF1_R.write(if on {
            with_software_notification(value)
        } else {
            without_software_notification(value)
        });
    }
}

/// The base of ERM_1, whose CR0 the test of XBIC_1 reads (section 51.6.1).
const ERM_1_BASE: u32 = 0x4000_C000;

/// The number of the first start-up check of the hardware safety mechanisms that failed, or
/// [`FAILED_CHECK_NONE`]. A debugger reads it at this symbol after the safe state.
// SAFETY: no other item of the kernel image has this symbol name, which the bench recipe reads.
#[unsafe(no_mangle)]
pub static SOPHRON_FAILED_CHECK: AtomicU32 = AtomicU32::new(FAILED_CHECK_NONE);

/// Gives `passed`, and records `number` as the failed check when it is false and no earlier check
/// failed.
fn check(number: u32, passed: bool) -> bool {
    if !passed {
        let _ = SOPHRON_FAILED_CHECK.compare_exchange(
            FAILED_CHECK_NONE,
            number,
            Ordering::SeqCst,
            Ordering::SeqCst,
        );
    }
    passed
}

/// Gives the register at `offset` of ERM `erm`, or `None` for an ERM or an offset that does not exist.
fn erm_register(erm: usize, offset: usize) -> Option<Register<u32>> {
    let (Some(registers), Some(index)) = (ERM_REGISTERS.get(erm), offset.checked_div(4)) else {
        return None;
    };
    registers.get(index)
}

/// Enables ERM_0 and ERM_1 after the RAM test (SPH-CHIP-S32K3-025, section 51.4): the clock of each
/// ERM, then a clear of each flag and count of each enabled channel that the initialisation of the RAM
/// set, then ENCIE of each enabled channel. Gives false when a clock does not start.
fn enable_erm() -> bool {
    if !enable_clocks(&REQ_ERM[..1]) || !enable_clocks(&REQ_ERM[1..]) {
        return false;
    }
    for (erm, channels) in ERM_CHANNELS.iter().enumerate() {
        for (register, (cr, sr)) in ERM_CR.iter().zip(ERM_SR.iter()).enumerate() {
            let flags = erm_control(channels, register) | erm_single_mask(channels, register);
            if let Some(status) = erm_register(erm, *sr) {
                status.write(flags);
            }
            if let Some(control) = erm_register(erm, *cr) {
                control.write(erm_control(channels, register));
            }
        }
        for channel in channels.iter() {
            if let Some(count) = erm_register(erm, erm_count_offset(*channel)) {
                count.write(0);
            }
        }
    }
    true
}

/// Sets the FCCU monitoring of each TCM of CM7_0 in DCMRWD4, after the memory preparation wrote the
/// TCMs, and tells whether it reads back (SPH-CHIP-S32K3-040).
fn monitor_tcms() -> bool {
    DCMRWD4_R.write(with_tcm_monitoring(DCMRWD4_R.read()));
    tcm_monitoring_holds(DCMRWD4_R.read())
}

/// Sets each enable of [`FAULT_MONITORING`] in DCM_GPR, the FCCU monitoring of the supplies and of
/// the software notification, keeps each other bit, and tells whether each enable reads back
/// (SPH-CHIP-S32K3-042).
fn monitor_faults() -> bool {
    let mut holds = true;
    for (offset, bits) in FAULT_MONITORING {
        let Some(word) = offset.checked_div(4) else {
            return false;
        };
        let Some(register) = DCM_REGISTERS.get(word) else {
            return false;
        };
        register.write(register.read() | bits);
        holds &= monitoring_holds(register.read(), bits);
    }
    holds
}

/// Selects FCCU_ERR0 and FCCU_ERR1 on the EOUT pads of the board, with the output and the input
/// buffer on (SPH-CHIP-S32K3-050). The pads stay high impedance until the configuration of the FCCU
/// activates the EOUT signals.
fn select_eout_pads(pads: &EoutPads) {
    for pad in [pads.eout0, pads.eout1] {
        if let Some(mscr) = element(SIUL2_MSCR, pad.pin) {
            mscr.write(pad.mscr);
        }
    }
}

/// Reads the MSCR and the input level of each EOUT pad and STAT of the FCCU, and tells whether they
/// show each pad with its MSCR value, the FCCU driving the non-faulty levels of the Bi-Stable protocol
/// and the pads at those levels (SPH-CHIP-S32K3-051). A pad with no register fails the check.
fn check_eout_pads(pads: &EoutPads) -> bool {
    let (eout0, eout1) = (pads.eout0.pin, pads.eout1.pin);
    let (Some(mscr0), Some(mscr1), Some(word0), Some(word1)) = (
        element(SIUL2_MSCR, eout0),
        element(SIUL2_MSCR, eout1),
        element(SIUL2_GPDI, gpdi_word(eout0)),
        element(SIUL2_GPDI, gpdi_word(eout1)),
    ) else {
        return false;
    };
    let reading = EoutReading {
        mscr0: mscr0.read(),
        mscr1: mscr1.read(),
        stat: FCCU_STAT_R.read(),
        level0: pad_level(word0.read(), eout0),
        level1: pad_level(word1.read(), eout1),
    };
    eout_pads_hold(pads, &reading)
}

/// The start-up steps up to the configuration of the FCCU, each check with its number
/// (SPH-CHIP-S32K3-052).
struct StartUp<'board, P> {
    eout: &'board EoutPads,
    processor: PhantomData<P>,
}

impl<P: InjectedRead> StartUpSteps for StartUp<'_, P> {
    fn bist_passed(&mut self) -> bool {
        check(CHECK_BIST_RESULTS, bist_passed(bist_results()))
    }

    fn lockstep_enabled(&mut self) -> bool {
        check(CHECK_LOCKSTEP_MODE, lockstep_enabled(DCMROF19_R.read()))
    }

    fn erm_holds(&mut self) -> bool {
        check(CHECK_ERM, enable_erm() && erm_holds())
    }

    fn tcm_monitoring_holds(&mut self) -> bool {
        check(CHECK_TCM_MONITORING, monitor_tcms())
    }

    fn fault_monitoring_holds(&mut self) -> bool {
        check(CHECK_FAULT_MONITORING, monitor_faults())
    }

    fn select_eout_pads(&mut self) {
        select_eout_pads(self.eout);
    }

    fn configure_fccu(&mut self) -> bool {
        check(CHECK_FCCU, configure_fccu(&mut Fccu::<P>(PhantomData)))
    }
}

/// Reads the end flags, the status and the errors of the last run of LBIST and MBIST from STCU2
/// (SPH-CHIP-S32K3-049).
fn bist_results() -> BistResults {
    BistResults {
        lbesw: STCU_LBESW0_R.read(),
        lbssw: STCU_LBSSW0_R.read(),
        mbesw: STCU_MBESW0_R.read(),
        mbssw: STCU_MBSSW0_R.read(),
        err_stat: STCU_ERR_STAT_R.read(),
    }
}

/// Gives the register at `offset` of the clock monitor at `base`, or `None` for an address past
/// CMU_6.
fn cmu_register(base: usize, offset: usize) -> Option<Register<u32>> {
    let Some(from_first) = base.checked_sub(CMU_0) else {
        return None;
    };
    let Some(byte) = from_first.checked_add(offset) else {
        return None;
    };
    let Some(word) = byte.checked_div(4) else {
        return None;
    };
    CMU_REGISTERS.get(word)
}

/// The register access of the clock monitors (section 56.5.3).
struct Monitors;

impl MonitorSteps for Monitors {
    /// Stops a monitor that earlier code left running, because a write of RCCR, HTCR, LTCR or IER
    /// while GCR.FCE is set gives a transfer error (section 56.5.3.1), then writes the settings,
    /// clears the events and starts the check.
    fn start(&mut self, base: usize, thresholds: Thresholds, interrupts: u32) {
        let (Some(gcr), Some(rccr), Some(htcr), Some(ltcr), Some(sr), Some(ier)) = (
            cmu_register(base, CMU_GCR),
            cmu_register(base, CMU_RCCR),
            cmu_register(base, CMU_HTCR),
            cmu_register(base, CMU_LTCR),
            cmu_register(base, CMU_SR),
            cmu_register(base, CMU_IER),
        ) else {
            return;
        };
        if gcr.read() & GCR_FCE != 0 {
            let _ = wait_for(sr, SR_RS, SR_RS);
            gcr.write(0);
        }
        rccr.write(thresholds.reference_count);
        htcr.write(thresholds.high);
        ltcr.write(thresholds.low);
        ier.write(interrupts);
        sr.write(SR_EVENTS);
        gcr.write(GCR_FCE);
    }

    fn events_arrived(&mut self, base: usize, events: u32) -> bool {
        let Some(sr) = cmu_register(base, CMU_SR) else {
            return false;
        };
        wait_for(sr, events, events)
    }

    /// Waits for SR.RS before the stop, as section 56.6.2 requires.
    fn stop(&mut self, base: usize) -> bool {
        let (Some(gcr), Some(sr)) = (cmu_register(base, CMU_GCR), cmu_register(base, CMU_SR))
        else {
            return false;
        };
        let running = wait_for(sr, SR_RS, SR_RS);
        gcr.write(0);
        sr.write(SR_EVENTS);
        running
    }

    fn events(&mut self, base: usize) -> u32 {
        let Some(sr) = cmu_register(base, CMU_SR) else {
            return SR_EVENTS;
        };
        sr.read() & SR_EVENTS
    }
}

/// Gives the clock monitors their clock, then tests each and starts each with its thresholds and its
/// interrupts (SPH-CHIP-S32K3-045, SPH-CHIP-S32K3-047, SPH-CHIP-S32K3-048). Gives false when the
/// clock does not start, the crystal gives no thresholds, or a test fails.
fn monitor_clocks(crystal_hz: u32) -> bool {
    let Some(monitors) = clock_monitors(crystal_hz) else {
        return false;
    };
    enable_clocks(&[REQ_CMU]) && test_and_start_monitors(&mut Monitors, &monitors)
}

/// Reads back each control register of ERM_0 and ERM_1, and tells whether each holds the value that
/// [`enable_erm`] wrote (SPH-CHIP-S32K3-033).
fn erm_holds() -> bool {
    for (erm, channels) in ERM_CHANNELS.iter().enumerate() {
        for (register, offset) in ERM_CR.iter().enumerate() {
            let Some(control) = erm_register(erm, *offset) else {
                return false;
            };
            if !erm_control_holds(control.read(), channels, register) {
                return false;
            }
        }
    }
    true
}

/// Reads and resets the corrected counts of the channels `channels` of each ERM, clears their
/// single-bit flags, and gives the sum of the counts and whether a non-correctable event is
/// recorded (section 51.3.1, section 51.5.10).
fn take_erm_counts(channels: &[&[u8]; 2]) -> (u32, bool) {
    let mut corrected = 0_u32;
    let mut uncorrectable = false;
    for (erm, list) in channels.iter().enumerate() {
        for (register, sr) in ERM_SR.iter().enumerate() {
            let Some(status) = erm_register(erm, *sr) else {
                continue;
            };
            let value = status.read();
            uncorrectable |= erm_uncorrectable(value, erm_control(list, register));
            status.write(value & erm_single_mask(list, register));
        }
        for channel in list.iter() {
            let Some(count) = erm_register(erm, erm_count_offset(*channel)) else {
                continue;
            };
            corrected = corrected.saturating_add(erm_corrected(count.read()));
            count.write(0);
        }
    }
    (corrected, uncorrectable)
}

/// The value of the safe-state word after the safe state, for a debugger.
pub const SAFE_STATE_ENTERED: u32 = 0x5AFE_5AFE;

/// The safe-state word: zero while the system runs, `SAFE_STATE_ENTERED` in the safe state. A
/// debugger reads it at this symbol (SPH-CHIP-S32K3-009).
// SAFETY: no other item of the kernel image has this symbol name, which the bench recipe reads.
#[unsafe(no_mangle)]
pub static SOPHRON_SAFE_STATE: AtomicU32 = AtomicU32::new(0);

/// The facts of the board declaration that the chip layer takes at the start.
#[derive(Clone, Copy)]
pub struct Board {
    /// The controlled pins (SPH-CHIP-S32K3-008).
    pub controlled: &'static [ControlledPin],
    /// The frequency of the crystal, from which the clock monitors take their thresholds
    /// (SPH-CHIP-S32K3-047).
    pub crystal_hz: u32,
    /// The pads of EOUT0 and EOUT1 (SPH-CHIP-S32K3-050).
    pub eout: EoutPads,
}

/// The chip layer of the S32K358 on CM7_0. `P` gives the processor operations of the architecture
/// layer (SPH-SHIM-047), and the injected read of the ECC tests (SPH-ARCH-V7M-022).
pub struct S32k3<P: Processor + InjectedRead> {
    clock: Clock,
    peripherals: &'static [TaskPeripheral],
    table: &'static [u8],
    buffers: &'static [Buffer],
    controlled: &'static [ControlledPin],
    crystal_hz: u32,
    eout: EoutPads,
    processor: PhantomData<P>,
}

impl<P: Processor + InjectedRead> S32k3<P> {
    /// Takes the peripherals of the tasks, the image table, whose interrupt records the layer routes,
    /// the DMA buffers of each DMA master, and the facts of the board. STM_0 counts from the reset
    /// handler.
    pub fn start(
        peripherals: &'static [TaskPeripheral],
        table: &'static [u8],
        buffers: &'static [Buffer],
        board: Board,
    ) -> S32k3<P> {
        S32k3 {
            clock: Clock::START,
            peripherals,
            table,
            buffers,
            controlled: board.controlled,
            crystal_hz: board.crystal_hz,
            eout: board.eout,
            processor: PhantomData,
        }
    }
}

impl<P: Processor + InjectedRead> Chip for S32k3<P> {
    const SELF_TEST_STEPS: &'static [SelfTestStep] = &SELF_TEST_STEPS;
    const SAFETY_MECHANISMS: &'static [Mechanism] = &SAFETY_MECHANISMS;
    const TASK_PERIPHERAL_AREAS: &'static [Area] = &crate::peripherals::TASK_PERIPHERAL_AREAS;
    const SAFETY_TASK_AREAS: &'static [Area] = &crate::peripherals::SAFETY_TASK_AREAS;
    const READ_ONLY_AREAS: &'static [Area] = &crate::peripherals::READ_ONLY_AREAS;
    /// The ERM interrupt reports only a non-correctable error, and the FCCU interrupt only the ALARM
    /// state of NCF\[0\] to NCF\[3\], so the default report, an uncorrectable fault, holds for both
    /// (SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-025, SPH-SHIM-064).
    const FAULT_IRQS: &'static [u8] = &FAULT_IRQS;

    /// Runs a step of the corrected errors: it reads and resets CORR_ERR_CNTn of the RAM channels or
    /// of the flash channels, and passes when the sum is zero and no non-correctable event is recorded
    /// (SPH-PORT-087, SPH-CHIP-S32K3-025). Runs the step of the clock monitors: it passes when no
    /// monitor holds an event (SPH-CHIP-S32K3-046).
    fn run_chip_step(&mut self, step: u8) -> bool {
        if step == CLOCK_MONITORS_STEP {
            let Some(monitors) = clock_monitors(self.crystal_hz) else {
                return false;
            };
            return clocks_hold(&mut Monitors, &monitors);
        }
        let channels = if step == RAM_ERRORS_STEP {
            &ERM_RAM_CHANNELS
        } else if step == FLASH_ERRORS_STEP {
            &ERM_FLASH_CHANNELS
        } else {
            return false;
        };
        let (corrected, uncorrectable) = take_erm_counts(channels);
        !uncorrectable && corrected == 0
    }

    fn alarm_irq(&self) -> u8 {
        ALARM_IRQ
    }

    /// Checks the results of a run of LBIST and MBIST before the image (SPH-CHIP-S32K3-049) and the
    /// lockstep mode, enables ERM_0 and ERM_1 and reads them back, sets the FCCU monitoring in
    /// DCM_GPR, selects the EOUT pads, configures and tests the FCCU, tests each hardware safety
    /// mechanism, then locks the FCCU and reads it back. A check that fails in these steps does not
    /// stop the steps that follow it, so that the safe state reaches EOUT (SPH-CHIP-S32K3-052). Then
    /// tests and starts the clock monitors, prepares each peripheral of the tasks, and checks the
    /// EOUT pads after the last write to a pad. Then routes the interrupts and the fault interrupts
    /// to CM7_0, and configures, locks and enables the XRDC. A step that fails records its number
    /// when no earlier step failed, and gives the safe state before the first task runs
    /// (SPH-CHIP-S32K3-031, SPH-CHIP-S32K3-033, SPH-CHIP-S32K3-042, SPH-CHIP-S32K3-050,
    /// SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-026, SPH-PORT-113, SPH-CHIP-S32K3-027, SPH-CHIP-S32K3-032,
    /// SPH-CHIP-S32K3-045, SPH-CHIP-S32K3-048, SPH-CHIP-S32K3-051, SPH-CHIP-S32K3-006,
    /// SPH-CHIP-S32K3-007, SPH-CHIP-S32K3-014). The FCCU and the tests come before the routing, so
    /// no injected fault interrupts a core.
    fn prepare_peripherals(&mut self, regions: &[RegionEntry]) {
        let mut start_up = StartUp::<P> {
            eout: &self.eout,
            processor: PhantomData,
        };
        let mut good = run_start_up_checks(&mut start_up)
            && check(CHECK_CLOCK_MONITORS, monitor_clocks(self.crystal_hz));
        for peripheral in self.peripherals {
            good &= prepare_peripheral(peripheral);
        }
        good = good && check(CHECK_EOUT_PADS, check_eout_pads(&self.eout));
        let table = Table::parse(self.table);
        let Ok(table) = table else {
            enter_safe_state(self.controlled, &[]);
        };
        route_interrupts(&mut Mscm, &table);
        good &= configure_xrdc(self.buffers, regions);
        if !good {
            enter_safe_state(self.controlled, &[]);
        }
    }

    /// Core 0 of the system runs on CM7_0 (SPH-CHIP-S32K3-001).
    fn core(&self) -> u8 {
        0
    }

    fn now_us(&mut self) -> u64 {
        self.clock.update(STM0_CNT.read())
    }

    /// Reads the UID in the UTEST area. The shim core calls it before the preparation enables the
    /// XRDC, whose plan opens no region of the UTEST area (SPH-CHIP-S32K3-015, SPH-SHIM-050).
    fn device_id(&mut self) -> Option<DeviceId> {
        let [low, high] = UID_WORDS;
        device_id_of([low.read(), high.read()])
    }

    fn set_alarm(&mut self, at_us: Option<u64>) {
        STM0_CCR0.write(0);
        STM0_CIR0.write(1);
        let Some(at_us) = at_us else {
            return;
        };
        let now = self.now_us();
        STM0_CMP0.write(alarm_compare(now, STM0_CNT.read(), at_us));
        STM0_CCR0.write(1);
    }

    fn enter_safe_state(&mut self, secrets: &[RegionEntry]) {
        enter_safe_state(self.controlled, secrets)
    }

    /// Computes the CRC-32C of a range of the program flash with the CRC module (SPH-PORT-101,
    /// SPH-CHIP-S32K3-029). The shim core calls it in the image check at boot, before
    /// `prepare_peripherals` enables the XRDC, which opens no slot of the CRC module.
    fn crc32c_of(&mut self, start: u32, length: u32) -> Option<u32> {
        crc_module_crc32c(start, length)
    }

    /// Each interrupt of a task is its own line of the interrupt controller of the processor. The
    /// alarm clears its flag in `set_alarm`.
    fn acknowledge(&mut self, irq: u8) {
        if irq == ALARM_IRQ {
            STM0_CIR0.write(1);
        }
    }

    /// The console keeps no state that a restarted task must not see: the driver writes each register
    /// that it uses when it starts (SPH-SUP-011).
    fn reset_peripherals(&mut self, _task: TaskIndex) {}
}
