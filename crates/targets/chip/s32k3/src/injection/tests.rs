// @relation(SPH-CHIP-S32K3-034, SPH-CHIP-S32K3-035, SPH-CHIP-S32K3-036, SPH-CHIP-S32K3-038, SPH-CHIP-S32K3-044, SPH-CHIP-S32K3-030, SPH-PORT-113, SPH-PORT-086, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the injection tests against a model of the EIM, the ECC of a memory, the ERM and the
//! FCCU, with each fault of a mechanism that a test must find.
#![allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// The faults of a mechanism that the model can hold.
#[derive(Clone, Copy, Debug, Default)]
struct Faults {
    /// A single-bit error gives the inverted data.
    no_correction: bool,
    /// A corrected error is not counted.
    no_count: bool,
    /// A double-bit error sets no non-correctable flag.
    no_detection: bool,
    /// A double-bit error sets no status of NCF\[2\].
    no_fccu: bool,
    /// A single-bit error sets the status of NCF\[2\].
    fccu_on_single: bool,
    /// An inverted input of the lockstep comparator sets no status of NCF\[0\].
    no_comparator: bool,
    /// A clear of a status of the FCCU does not return it to NORMAL.
    stuck_status: bool,
    /// A gasket compares no inverted monitor bit, so it raises no alarm.
    no_gasket_alarm: bool,
    /// An XBIC finds no error in an injected syndrome, so it raises no alarm.
    no_xbic_alarm: bool,
    /// A write of 1 to ESR.VLD of an XBIC does not clear it.
    stuck_xbic_status: bool,
    /// FCCU_SW_NCF0 does not reach NCF\[7\].
    no_notification: bool,
}

/// A model of the EIM channels, the ECC of each target memory, the ERM and the FCCU.
struct Model {
    faults: Faults,
    targets: Vec<EccTarget>,
    memory: BTreeMap<u32, u32>,
    descriptors: BTreeMap<(usize, u8, u8), u32>,
    enabled: BTreeSet<(usize, u8)>,
    global: BTreeSet<usize>,
    corrected: BTreeMap<(usize, u8), u32>,
    non_correctable: BTreeSet<(usize, u8)>,
    xbic: BTreeMap<usize, u32>,
    /// The XBIC instances whose ESR.VLD is set.
    xbic_recorded: BTreeSet<usize>,
    notification: bool,
    ncf: u32,
}

impl Model {
    fn new(faults: Faults) -> Model {
        let mut targets = SRAM_TARGETS.to_vec();
        targets.push(ITCM_TARGET);
        targets.extend(dtcm_targets(0x2001_0000));
        Model {
            faults,
            targets,
            memory: BTreeMap::new(),
            descriptors: BTreeMap::new(),
            enabled: BTreeSet::new(),
            global: BTreeSet::new(),
            corrected: BTreeMap::new(),
            non_correctable: BTreeSet::new(),
            xbic: BTreeMap::new(),
            xbic_recorded: BTreeSet::new(),
            notification: false,
            ncf: 0,
        }
    }

    /// A read through a gasket whose EIM_2 channel injects into its monitor raises NCF\[1\].
    fn pass_gaskets(&mut self, address: u32) {
        let injecting = GASKET_TARGETS.iter().any(|gasket| {
            gasket.read == address
                && self.global.contains(&EIM_2)
                && self.enabled.contains(&(EIM_2, gasket.channel))
                && self
                    .descriptors
                    .get(&(EIM_2, gasket.channel, GASKET_WORD))
                    .is_some_and(|mask| *mask != 0)
        });
        if injecting && !self.faults.no_gasket_alarm {
            self.ncf |= 1 << NCF_INTERCONNECT;
        }
    }

    /// The comparator sees an inverted input while channel 16 of EIM_0 is on with a mask.
    fn compare(&mut self) {
        let mask = self
            .descriptors
            .get(&(EIM_0, LOCKSTEP_CHANNEL, LOCKSTEP_WORD))
            .copied()
            .unwrap_or(0);
        let on = self.global.contains(&EIM_0) && self.enabled.contains(&(EIM_0, LOCKSTEP_CHANNEL));
        if on && mask != 0 && !self.faults.no_comparator {
            self.ncf |= 1 << NCF_LOCKSTEP;
        }
    }
}

impl InjectionSteps for Model {
    fn write_word(&mut self, address: u32, value: u32) {
        self.memory.insert(address, value);
    }
    fn write_descriptor(&mut self, eim: usize, channel: u8, word: u8, value: u32) {
        self.descriptors.insert((eim, channel, word), value);
        self.enabled.remove(&(eim, channel));
    }
    fn enable_channel(&mut self, eim: usize, channel: u8) {
        self.enabled.insert((eim, channel));
    }
    fn set_injection(&mut self, eim: usize, on: bool) {
        if on {
            self.global.insert(eim);
            self.compare();
        } else {
            self.global.remove(&eim);
        }
    }
    fn read_injected(&mut self, eim: usize, address: u32) -> u32 {
        // GEIEN is on for the read only, as in the injected read of the processor.
        self.global.insert(eim);
        self.pass_gaskets(address);
        self.global.remove(&eim);
        let value = self.memory.get(&address).copied().unwrap_or(0);
        let target = *self
            .targets
            .iter()
            .find(|target| target.eim == eim && target.test_word == address)
            .expect("a read of a test word");
        if !self.enabled.contains(&(eim, target.channel)) {
            return value;
        }
        let mask = self
            .descriptors
            .get(&(eim, target.channel, target.data_word))
            .copied()
            .unwrap_or(0);
        let key = (target.erm, target.erm_channel);
        if mask.count_ones() == 1 {
            if self.faults.fccu_on_single {
                self.ncf |= 1 << NCF_RAM;
            }
            if self.faults.no_correction {
                return value ^ mask;
            }
            if !self.faults.no_count {
                *self.corrected.entry(key).or_default() += 1;
            }
            return value;
        }
        if mask.count_ones() == 2 {
            if !self.faults.no_detection {
                self.non_correctable.insert(key);
            }
            if !self.faults.no_fccu {
                self.ncf |= 1 << NCF_RAM;
            }
        }
        value ^ mask
    }
    fn disable_channels(&mut self, eim: usize) {
        self.enabled.retain(|(owner, _)| *owner != eim);
    }
    fn take_corrected(&mut self, erm: usize, channel: u8) -> u32 {
        self.corrected.remove(&(erm, channel)).unwrap_or(0)
    }
    fn take_non_correctable(&mut self, erm: usize, channel: u8) -> bool {
        self.non_correctable.remove(&(erm, channel))
    }
    fn ncf_raised(&mut self, ncf: u32) -> bool {
        self.ncf & (1 << ncf) != 0
    }
    fn ncf_quiet(&mut self, ncf: u32) -> bool {
        self.ncf & (1 << ncf) == 0
    }
    fn clear_ncf(&mut self, ncf: u32) -> bool {
        if self.faults.stuck_status {
            return false;
        }
        // A source that still asserts its fault latches the status again, and the FCCU stays in
        // the ALARM state.
        let asserted = ncf == NCF_SOFTWARE && self.notification && !self.faults.no_notification;
        if asserted {
            return false;
        }
        self.ncf &= !(1 << ncf);
        true
    }
    fn set_software_notification(&mut self, on: bool) {
        self.notification = on;
        if on && !self.faults.no_notification {
            self.ncf |= 1 << NCF_SOFTWARE;
        }
    }
    fn set_xbic_injection(&mut self, xbic: usize, eir: u32) {
        self.xbic.insert(xbic, eir);
    }
    fn clear_xbic_status(&mut self, xbic: usize) -> bool {
        if !self.faults.stuck_xbic_status {
            self.xbic_recorded.remove(&xbic);
        }
        !self.xbic_recorded.contains(&xbic)
    }
    fn read_word(&mut self, address: u32) -> u32 {
        let injecting = XBIC_TARGETS.iter().find(|target| {
            target.read == address
                && self.xbic.get(&target.base).copied()
                    == Some(xbic_eir(target.port, CM7_0_INITIATOR))
        });
        if let Some(target) = injecting
            && !self.faults.no_xbic_alarm
        {
            self.ncf |= 1 << NCF_INTERCONNECT;
            self.xbic_recorded.insert(target.base);
        }
        self.memory.get(&address).copied().unwrap_or(0)
    }
}

/// EIR of section 18.6.3: EIE in bit 31, SLV in bits 14:12, MST in bits 11:8 and the syndrome in bits
/// 7:0; and the paths of core 0 of Table 69 and the gaskets of Table 277 (SPH-CHIP-S32K3-038).
/// @relation(SPH-CHIP-S32K3-038, scope=function, role=Verifies)
#[test]
fn the_interconnect_targets_are_the_paths_of_core_0() {
    assert_eq!(xbic_eir(2, 0), (1 << 31) | (2 << 12) | 1);
    assert_eq!(xbic_eir(7, 15), (1 << 31) | (7 << 12) | (15 << 8) | 1);
    assert_eq!(xbic_eir(8, 0), 0, "no port 8");
    assert_eq!(xbic_eir(0, 16), 0, "no initiator 16");
    assert_eq!((XBIC_EIR, CM7_0_INITIATOR, XBIC_SYNDROME), (4, 0, 1));
    let xbic: Vec<_> = XBIC_TARGETS
        .iter()
        .map(|t| (t.base, t.port, t.read))
        .collect();
    assert_eq!(
        xbic,
        [
            (0x4020_4000, 2, 0x2040_0000),
            (0x4020_8000, 0, 0x4000_C000),
            (0x4040_8000, 0, 0x2048_0000),
        ]
    );
    let gaskets: Vec<_> = GASKET_TARGETS.iter().map(|g| (g.channel, g.read)).collect();
    assert_eq!(
        gaskets,
        [
            (9, 0x2040_0000),
            (10, 0x2044_0000),
            (15, 0x2048_0000),
            (11, 0x2048_0000)
        ]
    );
    assert_eq!((GASKET_WORD, GASKET_MASK), (2, 1));
}

/// A working gasket passes, and the test ends with no injection and no status; a gasket that raises
/// no alarm, and a status that does not clear, fail (SPH-CHIP-S32K3-038).
/// @relation(SPH-CHIP-S32K3-038, SPH-PORT-113, scope=function, role=Verifies)
#[test]
fn the_gasket_test_finds_a_gasket_that_does_not_report() {
    for gasket in GASKET_TARGETS {
        let mut model = Model::new(Faults::default());
        assert!(test_gasket(&mut model, &gasket), "{gasket:?}");
        assert!(model.enabled.is_empty() && model.global.is_empty() && model.ncf == 0);
        for fault in [
            Faults {
                no_gasket_alarm: true,
                ..Faults::default()
            },
            Faults {
                stuck_status: true,
                ..Faults::default()
            },
        ] {
            assert!(!test_gasket(&mut Model::new(fault), &gasket), "{fault:?}");
        }
    }
}

/// A working XBIC passes, and the test ends with no injection, no status and no recorded error; an
/// XBIC that raises no alarm, a status that does not clear, and an ESR.VLD that does not clear fail
/// (SPH-CHIP-S32K3-038).
/// @relation(SPH-CHIP-S32K3-038, SPH-PORT-113, scope=function, role=Verifies)
#[test]
fn the_xbic_test_finds_an_xbic_that_does_not_report() {
    assert_eq!((XBIC_ESR, XBIC_ESR_VLD), (8, 1 << 31), "section 18.6.4");
    for target in XBIC_TARGETS {
        let mut model = Model::new(Faults::default());
        assert!(test_xbic(&mut model, &target), "{target:?}");
        assert_eq!(model.xbic.get(&target.base), Some(&0), "the injection ends");
        assert_eq!(model.ncf, 0);
        assert!(model.xbic_recorded.is_empty(), "ESR.VLD is clear");
        for fault in [
            Faults {
                no_xbic_alarm: true,
                ..Faults::default()
            },
            Faults {
                stuck_status: true,
                ..Faults::default()
            },
            Faults {
                stuck_xbic_status: true,
                ..Faults::default()
            },
        ] {
            assert!(!test_xbic(&mut Model::new(fault), &target), "{fault:?}");
        }
    }
}

/// Each target of the model: the SRAM, the ITCM and the D0TCM and D1TCM.
fn targets() -> Vec<EccTarget> {
    Model::new(Faults::default()).targets
}

/// The register layout of section 50.6: EICHnEN at bit 31 minus n, and each descriptor at 0x100
/// plus 0x40 for each channel.
/// @relation(SPH-PORT-113, scope=function, role=Verifies)
#[test]
fn the_eim_registers_are_those_of_the_reference_manual() {
    assert_eq!(
        (EIM_0, EIM_2, EIMCR, EICHEN, EIMCR_GEIEN),
        (0x4050_C000, 0x4051_4000, 0, 4, 1)
    );
    assert_eq!(channel_enable(0), 1 << 31);
    assert_eq!(channel_enable(16), 1 << 15);
    assert_eq!(channel_enable(31), 1);
    assert_eq!(channel_enable(32), 0, "no channel 32");
    assert_eq!(descriptor_offset(0, 0), Some(0x100));
    assert_eq!(descriptor_offset(1, 4), Some(0x150), "EICHD1_WORD4");
    assert_eq!(descriptor_offset(16, 1), Some(0x504));
    assert_eq!(descriptor_offset(32, 0), None);
}

/// The channels of Tables 275 and 277 and the ERM channels of Tables 292 and 294: SRAM0 to SRAM2 on
/// EIM_2 channels 0 to 2 with 64 data bits; the ITCM, D0TCM and D1TCM of CM7_0 on EIM_0 channels 10
/// to 12; the lockstep comparator on EIM_0 channel 16.
/// @relation(SPH-CHIP-S32K3-034, SPH-CHIP-S32K3-035, SPH-CHIP-S32K3-036, scope=function, role=Verifies)
#[test]
fn each_target_has_the_channels_of_the_reference_manual() {
    let sram: Vec<_> = SRAM_TARGETS
        .iter()
        .map(|t| (t.eim, t.channel, t.data_word, t.erm, t.erm_channel))
        .collect();
    assert_eq!(
        sram,
        [
            (EIM_2, 0, 2, 0, 0),
            (EIM_2, 1, 2, 0, 1),
            (EIM_2, 2, 2, 1, 0)
        ]
    );
    let words: Vec<_> = SRAM_TARGETS.iter().map(|t| t.test_word).collect();
    assert_eq!(
        words,
        [0x2040_0000, 0x2044_0000, 0x2048_0000],
        "the first double word of each"
    );
    assert_eq!(
        (
            ITCM_TARGET.eim,
            ITCM_TARGET.channel,
            ITCM_TARGET.data_word,
            ITCM_TARGET.erm_channel
        ),
        (EIM_0, 10, 2, 10)
    );
    let [d0, d1] = dtcm_targets(0x2001_0000);
    assert_eq!(
        (d0.channel, d0.data_word, d0.erm_channel, d0.test_word),
        (11, 1, 11, 0x2001_0000)
    );
    assert_eq!(
        (d1.channel, d1.data_word, d1.erm_channel, d1.test_word),
        (12, 1, 12, 0x2001_0004)
    );
    assert_eq!((LOCKSTEP_CHANNEL, LOCKSTEP_WORD, LOCKSTEP_MASK), (16, 1, 1));
}

/// Each test word has the alignment of the ECC word of its memory, and the masks invert one bit and
/// two bits (section 50.4).
/// @relation(SPH-CHIP-S32K3-035, SPH-CHIP-S32K3-036, scope=function, role=Verifies)
#[test]
fn each_test_word_is_aligned_to_its_ecc_word() {
    for target in targets() {
        let aligned = if target.data_word == 2 { 8 } else { 4 };
        assert_eq!(target.test_word % aligned, 0, "{target:?}");
    }
    assert_eq!((SINGLE_BIT.count_ones(), DOUBLE_BIT.count_ones()), (1, 2));
}

/// A store of a test goes only to the test word of a target that the test writes: each SRAM test word
/// and each word of the DTCM pair, and not the ITCM test word, a word beside a test word, or another
/// word of the SRAM (SPH-PORT-086).
/// @relation(SPH-PORT-086, SPH-CHIP-S32K3-035, SPH-CHIP-S32K3-036, scope=function, role=Verifies)
#[test]
fn a_store_of_a_test_goes_only_to_a_written_test_word() {
    let pair = 0x2001_0000;
    for target in SRAM_TARGETS.iter().chain(dtcm_targets(pair).iter()) {
        assert!(is_written_test_word(target.test_word, pair), "{target:?}");
        assert!(
            !is_written_test_word(target.test_word + 8, pair),
            "{target:?}"
        );
    }
    assert!(
        !is_written_test_word(ITCM_TARGET.test_word, pair),
        "the ITCM"
    );
    assert!(
        !is_written_test_word(0x2040_0004, pair),
        "the second word of SRAM0"
    );
    assert!(!is_written_test_word(pair + 4, 0x2001_0010), "another pair");
}

/// The ITCM takes only a 64-bit store of the core with a valid ECC code (section 3.5), so its test
/// keeps the zero that the memory preparation wrote, and writes nothing; each other test word gets
/// the pattern (SPH-CHIP-S32K3-030, SPH-CHIP-S32K3-036).
/// @relation(SPH-CHIP-S32K3-036, SPH-CHIP-S32K3-030, scope=function, role=Verifies)
#[test]
fn only_the_itcm_test_keeps_the_zero_of_the_memory_preparation() {
    assert_eq!((ITCM_TARGET.pattern, ITCM_TARGET.writes), (0, false));
    for target in SRAM_TARGETS.iter().chain(dtcm_targets(0x2001_0000).iter()) {
        assert_eq!(
            (target.pattern, target.writes),
            (TEST_PATTERN, true),
            "{target:?}"
        );
    }
    let mut model = Model::new(Faults::default());
    assert!(test_ecc(&mut model, &ITCM_TARGET));
    assert!(
        !model.memory.contains_key(&ITCM_TARGET.test_word),
        "the test writes no word of the ITCM"
    );
}

/// A working ECC passes its test, and the test ends with the test word zero, no channel enabled,
/// GEIEN clear, each mask clear, and no count, flag or status left (SPH-CHIP-S32K3-035,
/// SPH-CHIP-S32K3-036, SPH-PORT-113).
/// @relation(SPH-CHIP-S32K3-035, SPH-CHIP-S32K3-036, SPH-PORT-113, SPH-PORT-086, scope=function, role=Verifies)
#[test]
fn a_working_ecc_passes_and_the_test_leaves_no_trace() {
    for target in targets() {
        let mut model = Model::new(Faults::default());
        assert!(test_ecc(&mut model, &target), "{target:?}");
        let left = model.memory.get(&target.test_word).copied().unwrap_or(0);
        assert_eq!(left, 0, "{target:?}");
        assert!(
            model.enabled.is_empty() && model.global.is_empty(),
            "{target:?}"
        );
        assert!(
            model.descriptors.values().all(|mask| *mask == 0),
            "{target:?}"
        );
        assert!(
            model.corrected.is_empty() && model.non_correctable.is_empty(),
            "{target:?}"
        );
        assert_eq!(model.ncf, 0, "{target:?}");
    }
}

/// Each fault of an ECC, of its report to the ERM and of its report to the FCCU fails its test
/// (SPH-PORT-113).
/// @relation(SPH-CHIP-S32K3-035, SPH-CHIP-S32K3-036, SPH-PORT-113, scope=function, role=Verifies)
#[test]
fn each_fault_of_an_ecc_fails_its_test() {
    let faults = [
        Faults {
            no_correction: true,
            ..Faults::default()
        },
        Faults {
            no_count: true,
            ..Faults::default()
        },
        Faults {
            no_detection: true,
            ..Faults::default()
        },
        Faults {
            no_fccu: true,
            ..Faults::default()
        },
        Faults {
            fccu_on_single: true,
            ..Faults::default()
        },
        Faults {
            stuck_status: true,
            ..Faults::default()
        },
    ];
    for target in targets() {
        for fault in faults {
            let mut model = Model::new(fault);
            assert!(!test_ecc(&mut model, &target), "{fault:?} {target:?}");
        }
    }
}

/// A working comparator passes, and the test ends with channel 16 disabled, GEIEN clear and the
/// status of NCF\[0\] clear; a comparator that does not report, and a status that does not clear,
/// fail (SPH-CHIP-S32K3-034).
/// @relation(SPH-CHIP-S32K3-034, SPH-PORT-113, scope=function, role=Verifies)
#[test]
fn the_lockstep_test_finds_a_comparator_that_does_not_report() {
    let mut model = Model::new(Faults::default());
    assert!(test_lockstep(&mut model));
    assert!(model.enabled.is_empty() && model.global.is_empty());
    assert_eq!(
        model
            .descriptors
            .get(&(EIM_0, LOCKSTEP_CHANNEL, LOCKSTEP_WORD)),
        Some(&0)
    );
    assert_eq!(model.ncf, 0);
    for fault in [
        Faults {
            no_comparator: true,
            ..Faults::default()
        },
        Faults {
            stuck_status: true,
            ..Faults::default()
        },
    ] {
        let mut model = Model::new(fault);
        assert!(!test_lockstep(&mut model), "{fault:?}");
    }
}

/// A working software notification passes, and the test leaves FCCU_SW_NCF0 clear and the status of
/// NCF[7] clear; a notification that does not reach the FCCU, and a status that does not clear, fail.
/// The bit goes off before the clear of the status, which its source would latch again
/// (SPH-CHIP-S32K3-044).
/// @relation(SPH-CHIP-S32K3-044, SPH-PORT-113, scope=function, role=Verifies)
#[test]
fn the_software_notification_test_finds_a_notification_that_does_not_arrive() {
    let mut model = Model::new(Faults::default());
    assert!(test_software_notification(&mut model));
    assert!(!model.notification);
    assert_eq!(model.ncf, 0);
    for fault in [
        Faults {
            no_notification: true,
            ..Faults::default()
        },
        Faults {
            stuck_status: true,
            ..Faults::default()
        },
    ] {
        let mut model = Model::new(fault);
        assert!(!test_software_notification(&mut model), "{fault:?}");
    }
}
