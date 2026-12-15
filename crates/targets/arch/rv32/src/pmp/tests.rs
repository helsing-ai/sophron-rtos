// @relation(SPH-ARCH-RV32-005, SPH-SHIM-059, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;
use hs_sophron_table::REGION_DEVICE;

const RW: u32 = REGION_READ | REGION_WRITE;
const RX: u32 = REGION_READ | REGION_EXECUTE;

/// @relation(SPH-ARCH-RV32-005, scope=function, role=Verifies)
#[test]
fn a_napot_region_holds_its_base_and_its_size() {
    let region = RegionEntry {
        base: 0x2004_0000,
        size: 0x1000,
        attributes: RW,
    };
    let encoded = encode_region(&region, BitOrder::Standard).expect("a NAPOT region");
    assert_eq!(encoded.address, (0x2004_0000 | 0x7ff) >> 2);
    assert_eq!(decode_napot(encoded.address), (0x2004_0000, 0x1000));
    let smallest = RegionEntry {
        base: 0x2008_0020,
        size: 32,
        attributes: RW,
    };
    let encoded = encode_region(&smallest, BitOrder::Standard).expect("32 bytes");
    assert_eq!(decode_napot(encoded.address), (0x2008_0020, 32));
}

/// @relation(SPH-ARCH-RV32-005, scope=function, role=Verifies)
#[test]
fn a_region_that_napot_cannot_hold_is_refused() {
    let shaped = |base, size| {
        encode_region(
            &RegionEntry {
                base,
                size,
                attributes: RW,
            },
            BitOrder::Standard,
        )
    };
    assert_eq!(shaped(0x2000_0000, 16), None, "below the granule");
    assert_eq!(shaped(0x2000_0000, 0x3000), None, "not a power of two");
    assert_eq!(shaped(0x2000_0800, 0x1000), None, "not aligned to its size");
    assert_eq!(shaped(0x2000_0000, 0), None);
}

/// @relation(SPH-ARCH-RV32-005, scope=function, role=Verifies)
#[test]
fn the_access_bits_follow_the_bit_order_of_the_hart() {
    let code = RegionEntry {
        base: 0x1004_0000,
        size: 0x4000,
        attributes: RX,
    };
    let standard = encode_region(&code, BitOrder::Standard)
        .expect("code")
        .config;
    let swapped = encode_region(&code, BitOrder::ReadExecuteSwapped)
        .expect("code")
        .config;
    assert_eq!(standard, 0b0001_1101, "NAPOT, X and R");
    assert_eq!(swapped, 0b0001_1101, "R and X both set: the same byte");
    let data = RegionEntry {
        base: 0x2004_0000,
        size: 0x1000,
        attributes: RW,
    };
    assert_eq!(
        encode_region(&data, BitOrder::Standard)
            .expect("data")
            .config,
        0b0001_1011,
        "NAPOT, W and R in bit 0"
    );
    assert_eq!(
        encode_region(&data, BitOrder::ReadExecuteSwapped)
            .expect("data")
            .config,
        0b0001_1110,
        "NAPOT, W and R in bit 2 (erratum RP2350-E6)"
    );
    let device = RegionEntry {
        base: 0xd000_0180,
        size: 32,
        attributes: RW | REGION_DEVICE,
    };
    assert_eq!(
        encode_region(&device, BitOrder::Standard)
            .expect("device")
            .config
            & 0b100,
        0,
        "a device region is not executable"
    );
}

/// @relation(SPH-ARCH-RV32-005, scope=function, role=Verifies)
#[test]
fn only_the_napot_rules_are_accepted() {
    assert!(accepts_napot(MPU_BACKGROUND_DISABLED | MPU_NAPOT));
    assert!(!accepts_napot(MPU_BACKGROUND_DISABLED));
    assert!(!accepts_napot(
        MPU_BACKGROUND_DISABLED | hs_sophron_table::MPU_PMSAV8
    ));
    assert!(
        !accepts_napot(MPU_NAPOT),
        "the default map shall be disabled"
    );
}

/// @relation(SPH-ARCH-RV32-005, scope=function, role=Verifies)
#[test]
fn the_covers_close_the_hardwired_windows_with_no_access() {
    let covers = covers();
    for (cover, (base, size)) in covers.iter().zip(HARDWIRED_WINDOWS.iter()) {
        assert_eq!(
            decode_napot(cover.address),
            (u64::from(*base), u64::from(*size))
        );
        assert_eq!(
            cover.config, 0b0001_1000,
            "NAPOT with no access and no lock"
        );
    }
    assert_eq!(
        covers[0].address, 0x01ff_ffff,
        "the address of hardwired region 8"
    );
    assert_eq!(
        covers[1].address, 0x13ff_ffff,
        "the address of hardwired region 9"
    );
    assert_eq!(
        covers[2].address, 0x35ff_ffff,
        "the address of hardwired region 10"
    );
    assert_eq!(TASK_REGIONS, 5);
}

/// The registers as the hart holds them after the layer programs `regions` and the covers.
fn programmed(regions: &[RegionEntry]) -> PmpRead {
    let mut read = PmpRead {
        config: [0; 2],
        address: [0; DYNAMIC_REGIONS_USIZE],
    };
    let mut write = |slot: usize, region: PmpRegion| {
        read.address[slot] = region.address;
        read.config[slot >> 2] |= u32::from(region.config) << ((slot & 3) * 8);
    };
    for (slot, region) in regions.iter().enumerate() {
        write(
            slot,
            encode_region(region, BitOrder::ReadExecuteSwapped).unwrap(),
        );
    }
    for (offset, cover) in covers().iter().enumerate() {
        write(usize::from(TASK_REGIONS) + offset, *cover);
    }
    read
}

fn task_regions() -> [RegionEntry; 2] {
    [
        RegionEntry {
            base: 0x1000_0000,
            size: 0x1000,
            attributes: RX,
        },
        RegionEntry {
            base: 0x2004_0000,
            size: 0x1000,
            attributes: RW,
        },
    ]
}

/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn programmed_regions_and_covers_hold() {
    let regions = task_regions();
    let read = programmed(&regions);
    assert!(holds_regions(&regions, BitOrder::ReadExecuteSwapped, &read));
    assert!(holds_regions(
        &[],
        BitOrder::ReadExecuteSwapped,
        &programmed(&[])
    ));
}

/// The Hazard3 core of the RP2350 reads the two low bits of the address register of a NAPOT region
/// as zero: a region that the layer programs with the bits set reads back with them clear. Those
/// bits give no address at a granule of 32 bytes, so the registers hold the plan.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn the_granule_bits_of_an_address_register_are_not_compared() {
    let regions = task_regions();
    let mut read = programmed(&regions);
    for slot in [0, 1, 5, 6, 7] {
        read.address[slot] &= !GRANULE_BITS;
    }
    assert!(holds_regions(&regions, BitOrder::ReadExecuteSwapped, &read));
}

/// Each bit of each configuration word, and each bit of each address register of a region that is
/// on above the granule bits, is a difference from the plan.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn each_changed_bit_of_a_used_register_is_a_difference() {
    let regions = task_regions();
    let read = programmed(&regions);
    for word in 0..2 {
        for bit in 0..32 {
            let mut changed = read;
            changed.config[word] ^= 1 << bit;
            assert!(
                !holds_regions(&regions, BitOrder::ReadExecuteSwapped, &changed),
                "pmpcfg{word} bit {bit}"
            );
        }
    }
    let used = [0, 1, 5, 6, 7];
    for slot in used {
        for bit in 2..32 {
            let mut changed = read;
            changed.address[slot] ^= 1 << bit;
            assert!(
                !holds_regions(&regions, BitOrder::ReadExecuteSwapped, &changed),
                "pmpaddr{slot} bit {bit}"
            );
        }
    }
}

/// The address register of a region that is off is not used, so its value is not a difference.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn the_address_of_a_region_that_is_off_is_not_compared() {
    let regions = task_regions();
    let mut read = programmed(&regions);
    read.address[3] = 0xDEAD_BEEF;
    assert!(holds_regions(&regions, BitOrder::ReadExecuteSwapped, &read));
}

/// The standard bit order gives other configuration bytes, so the registers of one order do not
/// hold the plan of the other.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn the_other_bit_order_does_not_hold() {
    let regions = task_regions();
    let read = programmed(&regions);
    assert!(!holds_regions(&regions, BitOrder::Standard, &read));
}

/// More regions than the slots below the covers, and a region that does not encode, never hold.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn a_plan_that_the_layer_cannot_program_never_holds() {
    let read = programmed(&task_regions());
    let many = [task_regions()[1]; 6];
    assert!(!holds_regions(&many, BitOrder::ReadExecuteSwapped, &read));
    let odd = [RegionEntry {
        base: 0x2004_0010,
        size: 0x30,
        attributes: RW,
    }];
    assert!(!holds_regions(&odd, BitOrder::ReadExecuteSwapped, &read));
}
