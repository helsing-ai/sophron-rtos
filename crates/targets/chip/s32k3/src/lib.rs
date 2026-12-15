// @relation(SPH-CHIP-S32K3-001, SPH-CHIP-S32K3-002, SPH-CHIP-S32K3-004, SPH-CHIP-S32K3-005, SPH-CHIP-S32K3-011, SPH-CHIP-S32K3-012, SPH-PORT-058, SPH-PORT-075, SPH-PORT-076, SPH-CHIP-S32K3-015, SPH-CHIP-S32K3-016, SPH-CHIP-S32K3-021, SPH-PORT-062, SPH-PORT-085, SPH-PORT-099, SPH-CHIP-S32K3-029, SPH-PORT-101, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron chip layer for the NXP S32K358 (SPH-CHIP-S32K3-001). Core 0 of the system runs on the
//! lockstep pair CM7_0 and CM7_1.
//!
//! The boot ROM starts CM7_0 through the image header at the base of the program flash
//! (SPH-CHIP-S32K3-002). The reset handler initialises the RAM before it reads it
//! (SPH-CHIP-S32K3-003), and runs the processor at 240 MHz from the PLL and the crystal that the
//! board declares (SPH-CHIP-S32K3-004). STM_0 counts at 1 MHz and gives the time and the alarm
//! (SPH-CHIP-S32K3-005). The XRDC confines each DMA master to its DMA buffers (SPH-CHIP-S32K3-011 to
//! SPH-CHIP-S32K3-014). A task can own the GMAC as `eth` with its RMII pins and clocks
//! (SPH-CHIP-S32K3-016 to SPH-CHIP-S32K3-022).
//!
//! The values and the decisions are here for the host tests; the register access is in the target
//! build only.
#![cfg_attr(not(test), no_std)]
#![deny(unsafe_code)]
#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::float_arithmetic,
    clippy::integer_division,
    clippy::large_stack_arrays,
    clippy::mem_forget,
    clippy::string_slice
)]

/// The name of the chip layer, as a board declaration names it. The kernel build checks it against
/// the board (SPH-BLD-034).
pub const CHIP_NAME: &str = "s32k3";

/// The DMA isolation claim of the chip layer: true when it confines each bus master to its DMA
/// buffers (SPH-PORT-062, SPH-PORT-076). XRDC confines each bus master to its DMA buffers (SPH-CHIP-S32K3-011, SPH-CHIP-S32K3-012). The kernel build checks the claim against the board
/// declaration (SPH-BLD-046).
pub const DMA_ISOLATION: bool = true;

mod bist;
mod checks;
mod clock;
mod crc_unit;
mod device_id;
mod eout;
mod faults;
mod gmac;
mod header;
mod identity;
mod injection;
mod mechanisms;
mod memory;
mod monitors;
mod oscillator;
mod peripherals;
mod pins;
#[cfg(all(target_os = "none", target_arch = "arm"))]
#[allow(
    unsafe_code,
    reason = "the memory preparation runs before a stack exists"
)]
mod prepare;
mod ram;
mod registers;
mod reset;
mod selftest;
#[cfg(target_os = "none")]
#[allow(unsafe_code, reason = "the 64-bit store that sets the ECC of the SRAM")]
mod target;
mod xrdc;

pub use bist::{
    BistResults, ERR_STAT_ERRORS, STCU_ERR_STAT, STCU_LBESW0, STCU_LBSSW0, STCU_MBESW0,
    STCU_MBSSW0, STCU2, bist_passed,
};
pub use checks::{
    CHECK_BIST_RESULTS, CHECK_CLOCK_MONITORS, CHECK_DTCM_ECC, CHECK_EIM_CLOCK, CHECK_EOUT_PADS,
    CHECK_ERM, CHECK_FAULT_MONITORING, CHECK_FCCU, CHECK_FCCU_READ_BACK, CHECK_INTERCONNECT,
    CHECK_INTERCONNECT_ENABLE, CHECK_ITCM_ECC, CHECK_LOCKSTEP_COMPARATOR, CHECK_LOCKSTEP_MODE,
    CHECK_SOFTWARE_NOTIFICATION, CHECK_SRAM_ECC, CHECK_TCM_MONITORING, CM7_0_TCM_MONITORING,
    DCM_GPR, DCMROF19, DCMRWD4, DCMRWD4_SUPPLY_MONITORING, DCMRWD5, DCMRWD15,
    DCMRWD15_SUPPLY_MONITORING, ENEDC, ENEDC_VALUE, ENEDC1, ENEDC1_VALUE, FAILED_CHECK_NONE,
    FAULT_MONITORING, LOCKSTEP_EN, MSCM, SW_NCF_0_EN, StartUpSteps, erm_control_holds,
    interconnect_checks_hold, lockstep_enabled, monitoring_holds, run_start_up_checks,
    tcm_monitoring_holds, with_tcm_monitoring,
};
pub use clock::{ALARM_IRQ, Clock, MAX_ALARM_US, MIN_ALARM_US, alarm_compare};
pub use crc_unit::{
    CRC_POLYNOMIAL, CRC_SEED, CTRL_CRC32C, CTRL_WAS, FLASH_END, FLASH_START, UnitWrites, data_word,
    in_flash, unit_writes,
};
pub use device_id::{UID_BITS, UID_WORDS, UTEST_UID, device_id_of};
pub use eout::{
    EoutPads, EoutReading, FaultPad, GPDI, PHYSIC_ERROR_PIN_NON_FAULTY, STAT_PHYSIC_ERROR_PIN,
    eout_levels_hold, eout_pads, eout_pads_hold, fault_pad, gpdi_word, pad_level,
};
pub use faults::{
    CFG_INACTIVE, CFG_VALUE, DCMRWF1, EOUT_SIG_EN0_VALUE, ERM_BASES, ERM_CHANNELS, ERM_COUNT_MASK,
    ERM_CR, ERM_FLASH_CHANNELS, ERM_MULTI_IRQ, ERM_NCE_MASK, ERM_RAM_CHANNELS, ERM_SBC_MASK,
    ERM_SR, FAULT_IRQS, FCCU, FCCU_ALARM_IRQ, FCCU_CFG, FCCU_CONFIGURATION, FCCU_CTRL, FCCU_CTRLK,
    FCCU_EOUT_SIG_EN0, FCCU_IRQ_ALARM_EN0, FCCU_NCF_CFG0, FCCU_NCF_E0, FCCU_NCF_S0, FCCU_NCF_TO,
    FCCU_NCF_TOE0, FCCU_NCFF, FCCU_NCFK, FCCU_NCFS_CFG0, FCCU_NMI_EN0, FCCU_PERMNT_LOCK, FCCU_STAT,
    FCCU_SW_NCF0, FCCU_TRANS_LOCK, FOSU_COUNT, FccuSteps, IRQ_ALARM_EN0_VALUE, KEY_NCF_STATUS,
    KEY_OP1, KEY_OP2, NCF_CFG0_VALUE, NCF_CHANNELS, NCF_NUMBERS, NCF_SOFTWARE, NCF_TO_VALUE,
    NCF_TOE0_VALUE, NCFS_CFG0_VALUE, NMI_CHANNELS, NMI_EN0_VALUE, OP1, OP2, OPS_MASK,
    OPS_SUCCESSFUL, PERMANENT_LOCK, REQ_ERM, STATUS_ALARM, STATUS_MASK, STATUS_NORMAL,
    TRANS_UNLOCK, configure_fccu, erm_bits, erm_control, erm_corrected, erm_count_offset,
    erm_single_mask, erm_uncorrectable, with_software_notification, without_software_notification,
};
pub use gmac::{
    AIPS_PLAT_HZ, GMAC_IRQ, GMAC_PINS, MAC_CONF_SEL_MASK, MAC_CONF_SEL_RMII, MSCR_DSE,
    MUX_CSC_RMII, MUX_CSS_RMII, MUX_DC_BY_ONE, rmii_divider, rmii_selected, switched_to_rmii,
};
pub use header::{BOOT_CONFIGURATION, ImageHeader, MARKER, TAIL_WORDS, UNUSED, image_header};
pub use identity::{
    CORTEX_M7, CPUID_MASK, MIDR1_OFFSET, MIDR1_PART_MASK, S32K358, SIUL2_BASE, is_s32k358,
};
pub use injection::{
    CM7_0_INITIATOR, DOUBLE_BIT, EICHEN, EIM_0, EIM_2, EIMCR, EIMCR_GEIEN, EccTarget, GASKET_MASK,
    GASKET_TARGETS, GASKET_WORD, GasketTarget, ITCM_TARGET, InjectionSteps, LOCKSTEP_CHANNEL,
    LOCKSTEP_MASK, LOCKSTEP_WORD, NCF_FLASH, NCF_INTERCONNECT, NCF_LOCKSTEP, NCF_RAM, SINGLE_BIT,
    SRAM_TARGETS, TEST_PATTERN, XBIC_EIE, XBIC_EIR, XBIC_ESR, XBIC_ESR_VLD, XBIC_SYNDROME,
    XBIC_TARGETS, XbicTarget, channel_enable, descriptor_offset, dtcm_targets,
    is_written_test_word, test_ecc, test_gasket, test_lockstep, test_software_notification,
    test_xbic, xbic_eir,
};
pub use mechanisms::{
    EOUT_BOUND_US, FAULT_PATH_BOUND_US, SAFE_STATE_EOUT_BOUND_US, SAFETY_MECHANISMS,
};
pub use memory::{DTCM_END, DTCM_START, DTCM_WRITE_BYTES, ITCM_END, ITCM_START};
pub use monitors::{
    CMU_0, CMU_0_IRQ, CMU_3, CMU_4, CMU_GCR, CMU_HTCR, CMU_IER, CMU_LTCR, CMU_RCCR, CMU_SR,
    CRYSTAL_VARIATION_PPM, FIRC, GCR_FCE, HFREF_MAX, IER_SYNCHRONOUS, LFREF_MIN, Monitor,
    MonitorSteps, MonitoredClock, PLL_VARIATION_PPM, REQ_CMU, SR_EVENTS, SR_FHH, SR_FLL, SR_RS,
    Thresholds, WINDOWS_PER_SECOND, clock_monitors, clocks_hold, test_and_start_monitors,
    thresholds,
};
pub use oscillator::{Oscillator, PHI0_DIVIDER, PROCESSOR_HZ, VCO_HZ, multiplier, oscillator};
pub use peripherals::{
    BoardPin, ClockGate, ISOLATES_EACH_PIN, InterruptLine, PinFunction, READ_ONLY_AREAS,
    SAFETY_TASK_AREAS, TASK_PERIPHERAL_AREAS, TASK_PERIPHERALS, TaskPeripheral, board_pin,
    interrupt_line, is_peripheral_pin, port_pins, task_peripheral, with_card_detect, with_link,
    with_pins, with_vbus_detect,
};
pub use pins::{
    ControlledPin, MSCR_IBE, MSCR_OBE, MSCR_PUE, MSCR_PUS, MSCR_SMC, Stop, controlled_pin,
    pin_count, pin_index, pull_bits, safe_state_stop,
};
#[cfg(all(target_os = "none", target_arch = "arm"))]
pub use prepare::sophron_prepare_memory;
pub use ram::{DTCM, SRAM, TESTED_DOUBLES, TESTED_WORDS};
pub use reset::{
    ROUTE_CM7_0_LOCKED, ResetSteps, RoutingWrites, SRAM_END, SRAM_START, reset_sequence,
    route_interrupts,
};
pub use selftest::{
    CLOCK_MONITORS_STEP, CRC_PART_BOUND_US, CRC_PART_BYTES, ERRORS_BOUND_US, FLASH_ERRORS_STEP,
    RAM_ERRORS_STEP, SELF_TEST_STEPS,
};
#[cfg(target_os = "none")]
pub use target::{
    Board, S32k3, SAFE_STATE_ENTERED, SOPHRON_SAFE_STATE, enter_safe_state, reset, start_up,
};
pub use xrdc::{
    ACP_SECURE_READ_WRITE, BOOT_ROM_SLOTS, Buffer, CORE_AREAS, Controller, Domain, GRANULE,
    ListError, MAX_REGIONS, Plan, PlanError, Region, VALID_LOCKED, access_word, controller_of,
    core_assignment, descriptors, dma_assignment, dma_buffer_count, dma_buffers, master_domain,
    peripheral_slot, plan, region_words, writable_slot,
};

#[cfg(test)]
mod tests;
