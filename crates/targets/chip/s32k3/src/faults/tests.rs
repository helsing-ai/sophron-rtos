// @relation(SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-025, SPH-CHIP-S32K3-026, SPH-CHIP-S32K3-027, SPH-PORT-087, SPH-CHIP-S32K3-032, SPH-CHIP-S32K3-039, SPH-CHIP-S32K3-041, SPH-CHIP-S32K3-043, SPH-CHIP-S32K3-051, SPH-PORT-113, SPH-PORT-114, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the register values and the decisions of the ERM and the FCCU.
#![allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use super::*;
use hs_sophron_shim_core::{SafeStateSteps, apply_safe_state};
use hs_sophron_table::{REGION_READ, REGION_SECRET, REGION_WRITE, RegionEntry};
use std::collections::BTreeMap;

/// The channel bits of sections 51.5.2 and 51.5.5: channel 0 at bits 31 and 30 of CR0, channel 7 at
/// bits 3 and 2, channel 8 at bits 31 and 30 of CR1, channel 19 at bits 19 and 18 of CR2.
/// @relation(SPH-CHIP-S32K3-025, scope=function, role=Verifies)
#[test]
fn each_erm_channel_has_its_bits() {
    assert_eq!(erm_bits(0), (0, 1 << 31, 1 << 30));
    assert_eq!(erm_bits(1), (0, 1 << 27, 1 << 26));
    assert_eq!(erm_bits(7), (0, 1 << 3, 1 << 2));
    assert_eq!(erm_bits(8), (1, 1 << 31, 1 << 30));
    assert_eq!(erm_bits(16), (2, 1 << 31, 1 << 30));
    assert_eq!(erm_bits(19), (2, 1 << 19, 1 << 18));
    assert_eq!(erm_bits(21).0, 2);
}

/// CORR_ERR_CNTn of channel n is at 0x108 plus 0x10 times n (section 51.5.10).
/// @relation(SPH-CHIP-S32K3-025, scope=function, role=Verifies)
#[test]
fn each_erm_channel_has_its_counter() {
    assert_eq!(erm_count_offset(0), 0x108);
    assert_eq!(erm_count_offset(1), 0x118);
    assert_eq!(erm_count_offset(19), 0x238);
    assert_eq!(erm_count_offset(21), 0x258);
}

/// Each enabled channel has its two interrupt enables, and no other bit is set.
/// @relation(SPH-CHIP-S32K3-025, SPH-PORT-087, scope=function, role=Verifies)
#[test]
fn the_erm_enables_each_event_of_each_enabled_channel() {
    for (erm, channels) in ERM_CHANNELS.iter().enumerate() {
        let mut expected = [0_u32; 3];
        for channel in channels.iter() {
            let (index, _single, multi) = erm_bits(*channel);
            expected[index] |= multi;
        }
        for (register, value) in expected.iter().enumerate() {
            let control = erm_control(channels, register);
            assert_eq!(control, *value, "ERM_{erm} CR{register}");
            assert_eq!(control & !ERM_NCE_MASK, 0, "no single-bit interrupt");
            assert_eq!(erm_single_mask(channels, register), control << 1);
            assert_eq!(erm_single_mask(channels, register) & !ERM_SBC_MASK, 0);
        }
    }
    assert_eq!(
        erm_control(ERM_CHANNELS[1], 0),
        0x4000_0000,
        "ERM_1 SRAM2 only"
    );
    assert_eq!(
        erm_control(ERM_CHANNELS[0], 2),
        0x0444_0000,
        "ERM_0 the flash ports"
    );
}

/// The memories that the chip layer enables: each memory of CM7_0 and the shared memories, and no
/// memory of CM7_1 or CM7_2 (Table 292).
/// @relation(SPH-CHIP-S32K3-025, scope=function, role=Verifies)
#[test]
fn the_erm_covers_the_memories_of_cm7_0_and_the_shared_memories() {
    assert_eq!(ERM_CHANNELS[0], &[0, 1, 2, 3, 4, 5, 10, 11, 12, 17, 18, 19]);
    for channel in [6, 7, 8, 9, 13, 14, 15, 16] {
        assert!(
            !ERM_CHANNELS[0].contains(&channel),
            "CM7_1 channel {channel}"
        );
    }
    assert_eq!(ERM_BASES, [0x4025_C000, 0x4000_C000]);
    assert_eq!(REQ_ERM, [(1, 23), (0, 3)]);
}

/// A non-correctable event of an enabled channel is uncorrectable; a single-bit event and an event
/// of a channel that is not enabled are not.
/// @relation(SPH-CHIP-S32K3-025, SPH-PORT-087, scope=function, role=Verifies)
#[test]
fn a_non_correctable_event_is_uncorrectable() {
    let enabled = erm_control(ERM_CHANNELS[0], 0);
    assert!(erm_uncorrectable(1 << 30, enabled), "NCE0, SRAM0");
    assert!(erm_uncorrectable(1 << 10, enabled), "NCE5, D-cache data");
    assert!(!erm_uncorrectable(1 << 31, enabled), "SBC0");
    assert!(erm_uncorrectable(1 << 14, enabled), "NCE4, D-cache tag");
    let cr1 = erm_control(ERM_CHANNELS[0], 1);
    assert!(!erm_uncorrectable(1 << 30, cr1), "NCE8, CM7_1 D-cache tag");
    assert!(erm_uncorrectable(1 << 22, cr1), "NCE10, CM7_0 ITCM");
    assert!(!erm_uncorrectable(0, enabled));
    assert_eq!(ERM_COUNT_MASK, 0xFF);
}

/// The FCCU takes NCF[0] to NCF[4] and NCF[7] with the ALARM state and its interrupt, then EOUT in
/// the FAULT state; no channel has a functional reset. NCF[5] (debug) and NCF[6] (INTM)
/// stay disabled.
/// @relation(SPH-CHIP-S32K3-024, scope=function, role=Verifies)
#[test]
fn the_fccu_reacts_with_the_interrupt_and_eout_and_no_reset() {
    assert_eq!(NCF_CHANNELS, 0b1001_1111);
    assert_eq!(NCF_CHANNELS & 0b0110_0000, 0, "NCF[5] and NCF[6] disabled");
    assert_eq!(NCFS_CFG0_VALUE, 0, "no functional reset");
    assert_eq!(NCF_TOE0_VALUE, NCF_CHANNELS, "the ALARM state first");
    assert_eq!(
        IRQ_ALARM_EN0_VALUE, NCF_CHANNELS,
        "the interrupt of the ALARM state"
    );
    assert_eq!(
        EOUT_SIG_EN0_VALUE, NCF_CHANNELS,
        "EOUT for each enabled channel"
    );
}

/// The FAULT state of NCF[0] to NCF[4] raises the non-maskable interrupt; the FAULT state of NCF[7],
/// which only the safe state raises, does not (section 52.7.1.26).
/// @relation(SPH-CHIP-S32K3-041, scope=function, role=Verifies)
#[test]
fn the_fault_state_raises_the_nmi_for_each_channel_but_the_software_notification() {
    assert_eq!(NMI_EN0_VALUE, 0b1_1111);
    assert_eq!(NMI_EN0_VALUE & !NCF_CHANNELS, 0, "only enabled channels");
    assert_eq!(NMI_EN0_VALUE & (1 << NCF_SOFTWARE), 0, "no NMI for NCF[7]");
    assert_eq!(NCF_SOFTWARE, 7, "Table 296");
}

/// The first byte of the memory of the model of the safe state.
const MODEL_BASE: u32 = 0x2040_0000;
/// The bytes of the memory of the model of the safe state.
const MODEL_BYTES: u32 = 24;

/// A model of the steps of the safe state of the S32K3: the controlled pins, DCMRWF1 and the memory
/// of the secret regions. When `preempt_at` names a step, the non-maskable interrupt comes at that
/// step: the model runs the whole operation again, nested, and the first operation does not resume.
struct SafeState<'secrets> {
    secrets: &'secrets [RegionEntry],
    pins_inactive: bool,
    dcmrwf1: u32,
    memory: BTreeMap<u32, u8>,
    steps: usize,
    preempt_at: Option<usize>,
    stopped: bool,
}

impl<'secrets> SafeState<'secrets> {
    /// Runs the safe-state operation once, with the interrupt at step `preempt_at`, from DCMRWF1
    /// `dcmrwf1` and a memory with no zero byte.
    fn run(secrets: &'secrets [RegionEntry], preempt_at: Option<usize>, dcmrwf1: u32) -> Self {
        let mut state = Self {
            secrets,
            pins_inactive: false,
            dcmrwf1,
            memory: (MODEL_BASE..MODEL_BASE + MODEL_BYTES)
                .map(|address| (address, 0xA5))
                .collect(),
            steps: 0,
            preempt_at,
            stopped: false,
        };
        apply_safe_state(&mut state, secrets);
        state
    }

    /// Counts one step, runs the nested operation when the interrupt comes at it, and tells whether
    /// the step runs.
    fn step(&mut self) -> bool {
        if self.stopped {
            return false;
        }
        let at = self.steps;
        self.steps += 1;
        if self.preempt_at == Some(at) {
            self.preempt_at = None;
            let secrets = self.secrets;
            apply_safe_state(self, secrets);
            self.stopped = true;
            return false;
        }
        true
    }
}

impl SafeStateSteps for SafeState<'_> {
    fn outputs_inactive(&mut self) {
        if self.step() {
            self.pins_inactive = true;
        }
        if self.step() {
            self.dcmrwf1 = with_software_notification(self.dcmrwf1);
        }
    }

    fn zero_byte(&mut self, address: u32) {
        if self.step() {
            self.memory.insert(address, 0);
        }
    }
}

/// The secret regions of the model of the safe state: bytes 0 to 7 and 16 to 19 of its memory.
const MODEL_SECRETS: [RegionEntry; 2] = [
    RegionEntry {
        base: MODEL_BASE,
        size: 8,
        attributes: REGION_READ | REGION_WRITE | REGION_SECRET,
    },
    RegionEntry {
        base: MODEL_BASE + 16,
        size: 4,
        attributes: REGION_READ | REGION_WRITE | REGION_SECRET,
    },
];
/// DCMRWF1 of the model at the start of the safe state: the interface select of the GMAC for RMII.
const MODEL_DCMRWF1: u32 = 0b10 << 6;

/// One safe-state operation of the model leaves the controlled pins inactive, FCCU_SW_NCF0 set with
/// each other bit of DCMRWF1 kept, and each byte of each secret region zero, in one step for the
/// pins, one for DCMRWF1 and one for each secret byte (SPH-CHIP-S32K3-043, SPH-PORT-100).
/// @relation(SPH-CHIP-S32K3-043, scope=function, role=Verifies)
#[test]
fn one_safe_state_of_the_model_sets_each_output_and_secret_byte() {
    let once = SafeState::run(&MODEL_SECRETS, None, MODEL_DCMRWF1);
    assert!(once.pins_inactive);
    assert_eq!(once.dcmrwf1, MODEL_DCMRWF1 | FCCU_SW_NCF0);
    for (address, byte) in &once.memory {
        let offset = address - MODEL_BASE;
        let in_secret = offset < 8 || (16..20).contains(&offset);
        assert_eq!(*byte == 0, in_secret, "byte {offset}");
    }
    assert_eq!(once.steps, 2 + 8 + 4);
}

/// After a fault of NCF[0] to NCF[4], the non-maskable interrupt runs the safe-state operation
/// again, nested, and the first operation does not resume. For each step at which the interrupt can
/// come, the nested operation leaves the same state as one operation does (SPH-CHIP-S32K3-041).
/// @relation(SPH-CHIP-S32K3-041, scope=function, role=Verifies)
#[test]
fn the_nmi_in_the_safe_state_completes_the_safe_state() {
    let once = SafeState::run(&MODEL_SECRETS, None, MODEL_DCMRWF1);
    for at in 0..once.steps {
        let nested = SafeState::run(&MODEL_SECRETS, Some(at), MODEL_DCMRWF1);
        assert!(nested.stopped, "the interrupt comes at step {at}");
        assert_eq!(nested.pins_inactive, once.pins_inactive, "step {at}");
        assert_eq!(nested.dcmrwf1, once.dcmrwf1, "step {at}");
        assert_eq!(nested.memory, once.memory, "step {at}");
    }
}

/// The fake fault of the start-up test reaches each enabled channel once, in order
/// (SPH-CHIP-S32K3-026).
/// @relation(SPH-CHIP-S32K3-026, scope=function, role=Verifies)
#[test]
fn the_fake_faults_reach_each_enabled_channel() {
    assert_eq!(NCF_NUMBERS, [0, 1, 2, 3, 4, 7]);
    let mut mask = 0_u32;
    for channel in NCF_NUMBERS {
        assert_eq!(mask & (1 << channel), 0, "channel {channel} twice");
        mask |= 1 << channel;
    }
    assert_eq!(mask, NCF_CHANNELS);
}

/// The channels are software-recoverable, and CFG drives the EOUT signals in the Bi-Stable protocol
/// from the state machine (section 52.7.1.4).
/// @relation(SPH-CHIP-S32K3-024, scope=function, role=Verifies)
#[test]
fn the_eout_signals_follow_the_state_machine() {
    assert_eq!(
        NCF_CFG0_VALUE, 0xFF,
        "software-recoverable, the reset value"
    );
    assert_eq!(
        CFG_VALUE & (1 << 24),
        1 << 24,
        "the EOUT signals are active"
    );
    assert_eq!((CFG_VALUE >> 6) & 0b111, 0b010, "Bi-Stable");
    assert_eq!((CFG_VALUE >> 22) & 0b11, 0, "the state machine drives EOUT");
    assert_eq!(CFG_VALUE & (1 << 3), 0, "PS = 0: non-faulty EOUT[1:0] = 01");
}

/// The safe state sets FCCU_SW_NCF0, bit 2 of DCMRWF1 at offset 0x600 of DCM_GPR (section 38.2.48),
/// and keeps each other bit, which holds the interface select of the GMAC (SPH-CHIP-S32K3-043).
/// @relation(SPH-CHIP-S32K3-043, scope=function, role=Verifies)
#[test]
fn the_software_notification_keeps_the_other_bits_of_dcmrwf1() {
    assert_eq!((DCMRWF1, FCCU_SW_NCF0), (0x600, 1 << 2));
    let rmii = 0b10 << 6;
    assert_eq!(with_software_notification(rmii), rmii | (1 << 2));
    assert_eq!(without_software_notification(rmii | (1 << 2)), rmii);
    for value in [0, u32::MAX, 0x5A5A_5A5A, 0xA5A5_A5A5] {
        assert_eq!(
            with_software_notification(value) & !FCCU_SW_NCF0,
            value & !FCCU_SW_NCF0
        );
        assert_ne!(with_software_notification(value) & FCCU_SW_NCF0, 0);
        assert_eq!(without_software_notification(value), value & !FCCU_SW_NCF0);
    }
}

/// The configuration first writes CFG with the EOUT signals inactive, so that CFG_VALUE then
/// activates them and they take opposite levels (section 52.3.5).
/// @relation(SPH-CHIP-S32K3-051, scope=function, role=Verifies)
#[test]
fn the_eout_signals_are_activated_from_inactive() {
    assert_eq!(CFG_INACTIVE & (1 << 24), 0, "inactive");
    assert_eq!(
        CFG_INACTIVE | (1 << 24),
        CFG_VALUE,
        "only the activation differs"
    );
}

/// The interrupts of the interrupt map of the S32K358: the multi-bit ECC error of the ERM and the
/// ALARM state of the FCCU.
/// @relation(SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-025, scope=function, role=Verifies)
#[test]
fn the_fault_interrupts_are_those_of_the_interrupt_map() {
    assert_eq!(FCCU_ALARM_IRQ, 189);
    assert_eq!(ERM_MULTI_IRQ, 37);
}

/// The keys and offsets of section 52.7.1.
/// @relation(SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-027, scope=function, role=Verifies)
#[test]
fn the_fccu_keys_are_those_of_the_reference_manual() {
    assert_eq!((KEY_OP1, OP1), (0x9137_56AF, 1));
    assert_eq!((KEY_OP2, OP2), (0x825A_132B, 2));
    assert_eq!(KEY_NCF_STATUS, 0xAB34_98FE);
    assert_eq!(TRANS_UNLOCK, 0xBC);
    assert_eq!(PERMANENT_LOCK, 0xFF);
    assert_eq!(FCCU, 0x4038_4000);
    assert_eq!((FCCU_NCFF, FCCU_PERMNT_LOCK, FCCU_STAT), (0xDC, 0xF4, 0xC0));
    assert_eq!(
        (FCCU_IRQ_ALARM_EN0, FCCU_NMI_EN0, FCCU_EOUT_SIG_EN0),
        (0xFC, 0x10C, 0x11C)
    );
}

/// One step of the configuration of the FCCU, as the recording steps see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Unlock,
    Status,
    Run(u32, u32),
    Configure,
    Inject(u32),
    Clear(u32),
    TestMechanisms,
    Lock,
    ReadBack,
}

/// Steps that record their order, with the status of the FCCU, the operations that fail, the
/// channels whose fake fault does not arrive, and the results of the mechanism tests and of the
/// read-back.
struct Recording {
    steps: Vec<Step>,
    first_status: u32,
    failing_op: Option<u32>,
    lost: Option<u32>,
    stuck: Option<u32>,
    mechanisms_pass: bool,
    configuration_holds: bool,
}

impl Recording {
    fn new() -> Recording {
        Recording {
            steps: Vec::new(),
            first_status: STATUS_NORMAL,
            failing_op: None,
            lost: None,
            stuck: None,
            mechanisms_pass: true,
            configuration_holds: true,
        }
    }

    fn run(mut self) -> (bool, Vec<Step>) {
        let good = configure_fccu(&mut self);
        (good, self.steps)
    }
}

impl FccuSteps for Recording {
    fn unlock(&mut self) {
        self.steps.push(Step::Unlock);
    }
    fn status(&mut self) -> u32 {
        self.steps.push(Step::Status);
        self.first_status
    }
    fn run(&mut self, key: u32, op: u32) -> bool {
        self.steps.push(Step::Run(key, op));
        self.failing_op != Some(op)
    }
    fn write_configuration(&mut self) {
        self.steps.push(Step::Configure);
    }
    fn clear_status(&mut self, channel: u32) -> bool {
        self.steps.push(Step::Clear(channel));
        self.stuck != Some(channel)
    }
    fn inject(&mut self, channel: u32) -> bool {
        self.steps.push(Step::Inject(channel));
        self.lost != Some(channel)
    }
    fn test_mechanisms(&mut self) -> bool {
        self.steps.push(Step::TestMechanisms);
        self.mechanisms_pass
    }
    fn lock(&mut self) {
        self.steps.push(Step::Lock);
    }
    fn configuration_holds(&mut self) -> bool {
        self.steps.push(Step::ReadBack);
        self.configuration_holds
    }
}

/// The configuration runs in CONFIG state, between OP1 and OP2; the fake faults, then the tests of
/// the mechanisms, run in NORMAL state; the lock and then the read-back come last
/// (SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-026, SPH-CHIP-S32K3-027, SPH-CHIP-S32K3-032, SPH-PORT-113).
/// @relation(SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-026, SPH-CHIP-S32K3-027, SPH-CHIP-S32K3-032, SPH-PORT-113, scope=function, role=Verifies)
#[test]
fn the_fccu_is_configured_then_tested_then_locked() {
    let (good, steps) = Recording::new().run();
    assert!(good);
    assert_eq!(
        steps,
        [
            Step::Unlock,
            Step::Status,
            Step::Run(KEY_OP1, OP1),
            Step::Configure,
            Step::Run(KEY_OP2, OP2),
            Step::Inject(0),
            Step::Clear(0),
            Step::Inject(1),
            Step::Clear(1),
            Step::Inject(2),
            Step::Clear(2),
            Step::Inject(3),
            Step::Clear(3),
            Step::Inject(4),
            Step::Clear(4),
            Step::Inject(7),
            Step::Clear(7),
            Step::TestMechanisms,
            Step::Lock,
            Step::ReadBack,
        ]
    );
}

/// A mechanism test that fails fails the configuration before the lock, so that the FCCU stays
/// unlocked and nothing reads it back (SPH-PORT-113).
/// @relation(SPH-PORT-113, SPH-CHIP-S32K3-027, scope=function, role=Verifies)
#[test]
fn a_failed_mechanism_test_fails_before_the_lock() {
    let mut recording = Recording::new();
    recording.mechanisms_pass = false;
    let (good, steps) = recording.run();
    assert!(!good);
    assert_eq!(steps.last(), Some(&Step::TestMechanisms));
}

/// A configuration that does not read back after the lock fails (SPH-CHIP-S32K3-032).
/// @relation(SPH-CHIP-S32K3-032, SPH-PORT-114, scope=function, role=Verifies)
#[test]
fn a_configuration_that_does_not_read_back_fails() {
    let mut recording = Recording::new();
    recording.configuration_holds = false;
    let (good, steps) = recording.run();
    assert!(!good);
    assert!(steps.ends_with(&[Step::Lock, Step::ReadBack]), "{steps:?}");
}

/// The configuration that the chip layer writes, and reads back: each register once, with NCF_E0
/// last, so that no channel is enabled with a part of its reaction (section 52.5.2.3), and NCF_TO of
/// SPH-CHIP-S32K3-039 (SPH-CHIP-S32K3-032).
/// @relation(SPH-CHIP-S32K3-032, SPH-CHIP-S32K3-039, scope=function, role=Verifies)
#[test]
fn the_configuration_writes_each_register_once_with_ncf_e0_last() {
    assert_eq!(
        FCCU_CONFIGURATION,
        [
            (FCCU_CFG, CFG_VALUE),
            (FCCU_NCF_CFG0, NCF_CFG0_VALUE),
            (FCCU_NCFS_CFG0, NCFS_CFG0_VALUE),
            (FCCU_NCF_TOE0, NCF_TOE0_VALUE),
            (FCCU_NCF_TO, NCF_TO_VALUE),
            (FCCU_IRQ_ALARM_EN0, IRQ_ALARM_EN0_VALUE),
            (FCCU_NMI_EN0, NMI_EN0_VALUE),
            (FCCU_EOUT_SIG_EN0, EOUT_SIG_EN0_VALUE),
            (FCCU_NCF_E0, NCF_CHANNELS),
        ]
    );
    assert_eq!(FCCU_NCF_TO, 0xB4, "section 52.7.1.11");
    assert_eq!(NCF_TO_VALUE, 240_000, "5 ms of the 48 MHz FIRC");
    const { assert!(NCF_TO_VALUE < FOSU_COUNT, "section 52.7.1.11") };
    assert_eq!(FOSU_COUNT, 0x0006_9780, "section 52.1.4");
}

/// A fake fault that does not arrive on any channel fails the configuration, clears its status and
/// locks nothing (SPH-CHIP-S32K3-026).
/// @relation(SPH-CHIP-S32K3-026, scope=function, role=Verifies)
#[test]
fn a_lost_fake_fault_fails() {
    for channel in NCF_NUMBERS {
        let mut recording = Recording::new();
        recording.lost = Some(channel);
        let (good, steps) = recording.run();
        assert!(!good, "channel {channel}");
        assert_eq!(steps.last(), Some(&Step::Clear(channel)));
        assert!(!steps.contains(&Step::Lock));
    }
}

/// An FCCU that is not in NORMAL state at the start, and an operation that does not succeed, each
/// fail the configuration.
/// @relation(SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-026, scope=function, role=Verifies)
#[test]
fn a_step_that_fails_fails_the_configuration() {
    for status in [0b001, STATUS_ALARM, 0b011] {
        let mut recording = Recording::new();
        recording.first_status = status;
        let (good, steps) = recording.run();
        assert!(!good, "status {status:#b}");
        assert_eq!(steps, [Step::Unlock, Step::Status]);
    }
    for op in [OP1, OP2] {
        let mut recording = Recording::new();
        recording.failing_op = Some(op);
        let (good, steps) = recording.run();
        assert!(!good, "OP{op}");
        assert!(!steps.contains(&Step::Inject(0)));
        assert!(!steps.contains(&Step::Lock));
    }
}

/// The RAM channels and the flash channels together are the enabled channels, and no channel is in
/// both.
/// @relation(SPH-CHIP-S32K3-025, scope=function, role=Verifies)
#[test]
fn the_ram_and_flash_channels_divide_the_enabled_channels() {
    for erm in 0..2 {
        let mut both: Vec<u8> = ERM_RAM_CHANNELS[erm]
            .iter()
            .chain(ERM_FLASH_CHANNELS[erm].iter())
            .copied()
            .collect();
        both.sort_unstable();
        assert_eq!(both, ERM_CHANNELS[erm], "ERM_{erm}");
    }
    assert_eq!(ERM_FLASH_CHANNELS[0], &[17, 18, 19]);
}

/// An FCCU that does not return to NORMAL after the clear of a fake fault fails the configuration,
/// and locks nothing (SPH-CHIP-S32K3-026).
/// @relation(SPH-CHIP-S32K3-026, scope=function, role=Verifies)
#[test]
fn an_fccu_that_stays_in_alarm_fails() {
    for channel in NCF_NUMBERS {
        let mut recording = Recording::new();
        recording.stuck = Some(channel);
        let (good, steps) = recording.run();
        assert!(!good, "an FCCU that stays in ALARM after channel {channel}");
        assert_eq!(steps.last(), Some(&Step::Clear(channel)));
        assert!(!steps.contains(&Step::Lock));
    }
}

/// The fault interrupts are the ERM, the FCCU and CMU_0, and a count reads its low byte only
/// (SPH-SHIM-063, section 51.5.10).
/// @relation(SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-025, SPH-CHIP-S32K3-045, scope=function, role=Verifies)
#[test]
fn the_fault_interrupts_are_the_erm_the_fccu_and_the_oscillator_monitor() {
    assert_eq!(FAULT_IRQS, [37, 189, 84]);
    assert_eq!(erm_corrected(0), 0);
    assert_eq!(erm_corrected(0xFF), 255);
    assert_eq!(erm_corrected(0xFFFF_FF01), 1, "the reserved bits");
}
