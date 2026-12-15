// @relation(SPH-PORT-091, SPH-SHIM-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the self-test list rules.

use super::{
    AnnexTable, SelfTestStep, StepKind, arch_steps_are_valid, chip_steps_are_valid,
    lists_are_valid, step_at,
};

const CRC: SelfTestStep = SelfTestStep {
    kind: StepKind::ImageCrc { part_bytes: 1024 },
    part: "flash: kernel image, image table and task images",
    technique: "CRC-32C signature of a double word (IEC 61508-7 A.4.4)",
    table: AnnexTable::A5,
    bound_us: 100,
};

const CHIP: SelfTestStep = SelfTestStep {
    kind: StepKind::Chip(0),
    part: "RAM ECC",
    technique: "corrected error count",
    table: AnnexTable::A6,
    bound_us: 10,
};

/// @relation(SPH-PORT-091, scope=function, role=Verifies)
#[test]
fn a_step_is_complete_only_with_a_part_a_technique_and_a_bound() {
    assert!(CRC.is_complete());
    assert!(CHIP.is_complete());
    for incomplete in [
        SelfTestStep { part: "", ..CRC },
        SelfTestStep {
            technique: "",
            ..CRC
        },
        SelfTestStep { bound_us: 0, ..CRC },
        SelfTestStep {
            bound_us: 0,
            ..CHIP
        },
    ] {
        assert!(!incomplete.is_complete(), "{incomplete:?}");
    }
    assert!(
        SelfTestStep {
            bound_us: 1,
            ..CHIP
        }
        .is_complete()
    );
}

/// @relation(SPH-SHIM-062, scope=function, role=Verifies)
#[test]
fn the_part_of_the_crc_step_is_a_whole_number_of_chunks_and_not_zero() {
    for (part_bytes, complete) in [(0, false), (1, false), (63, false), (64, true), (65, false)] {
        let step = SelfTestStep {
            kind: StepKind::ImageCrc { part_bytes },
            ..CRC
        };
        assert_eq!(step.is_complete(), complete, "{part_bytes}");
    }
}

const ARCH: SelfTestStep = SelfTestStep {
    kind: StepKind::Arch(0),
    part: "memory protection unit",
    technique: "read-back of the region registers",
    table: AnnexTable::A8,
    bound_us: 20,
};

/// @relation(SPH-PORT-091, scope=function, role=Verifies)
#[test]
fn each_layer_states_only_complete_steps_of_its_own_kind() {
    let cases: [(&[SelfTestStep], bool, bool); 6] = [
        (&[], true, false),
        (&[ARCH, ARCH], true, false),
        (&[CRC], false, true),
        (&[CRC, CHIP], false, true),
        (&[CHIP], false, false),
        (
            &[
                CRC,
                SelfTestStep {
                    bound_us: 0,
                    ..CHIP
                },
            ],
            false,
            false,
        ),
    ];
    for (steps, arch, chip) in cases {
        assert_eq!(arch_steps_are_valid(steps), arch, "arch {steps:?}");
        assert_eq!(chip_steps_are_valid(steps), chip, "chip {steps:?}");
    }
    assert!(
        !chip_steps_are_valid(&[CRC, ARCH]),
        "an arch step in the chip list"
    );
}

/// @relation(SPH-PORT-091, SPH-SHIM-062, scope=function, role=Verifies)
#[test]
fn a_list_holds_one_crc_step_and_at_most_256_steps() {
    let cases: [(&[SelfTestStep], &[SelfTestStep], bool); 5] = [
        (&[], &[CRC], true),
        (&[ARCH], &[CHIP, CRC, CHIP], true),
        (&[], &[], false),
        (&[ARCH], &[CHIP], false),
        (&[], &[CRC, CRC], false),
    ];
    for (arch, chip, valid) in cases {
        assert_eq!(lists_are_valid(arch, chip), valid, "{arch:?} {chip:?}");
    }
    let mut most = vec![CHIP; 255];
    most.push(CRC);
    assert!(lists_are_valid(&[], &most), "256 steps");
    assert!(!lists_are_valid(&[ARCH], &most), "257 steps");
}

/// @relation(SPH-PORT-091, scope=function, role=Verifies)
#[test]
fn the_list_is_the_arch_steps_then_the_chip_steps() {
    let arch = [ARCH];
    let chip = [CRC, CHIP];
    assert_eq!(step_at(&arch, &chip, 0), Some(ARCH));
    assert_eq!(step_at(&arch, &chip, 1), Some(CRC));
    assert_eq!(step_at(&arch, &chip, 2), Some(CHIP));
    assert_eq!(step_at(&arch, &chip, 3), None);
    assert_eq!(step_at(&[], &chip, 0), Some(CRC));
    assert_eq!(step_at(&[], &chip, 255), None);
}
