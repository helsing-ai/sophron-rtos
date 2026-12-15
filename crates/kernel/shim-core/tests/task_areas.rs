// @relation(SPH-SHIM-072, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the areas that a region of a task may lie in (SPH-SHIM-072): the pure check, and the
//! boot against the target model.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

mod support;

use hs_sophron_shim_core::{
    Area, BootAreas, DeviceAreas, ShimCore, TaskAreas, area_holds, area_overlaps, areas_hold,
    areas_overlap, region_permitted, table_regions_permitted,
};
use hs_sophron_table::{
    FIRST_REGION_OFFSET, HEADER_LEN, REGION_DEVICE, REGION_READ, REGION_SHARED, REGION_WRITE,
    RegionEntry, TASK_LEN, TASK_REGION_COUNT_OFFSET, Table,
};
use support::{
    Action, MEMORY_BASE, MODEL_PERIPHERAL_AREAS, MODEL_READ_ONLY_AREAS, MODEL_SAFETY_AREAS,
    MODEL_TASK_AREAS, ModelArch, ModelChip, STACK_BYTES, Spec, make_state, qm, regions_of, safety,
    table_of,
};

const AREA: Area = Area {
    base: 0x2000_0000,
    size: 0x1000,
};

fn region(base: u32, size: u32, attributes: u32) -> RegionEntry {
    RegionEntry {
        base,
        size,
        attributes,
    }
}

/// An area holds a region only when it holds each byte of it.
/// @relation(SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn an_area_holds_a_region_only_when_each_byte_is_inside() {
    assert!(area_holds(&AREA, &region(0x2000_0000, 0x1000, 0)));
    assert!(area_holds(&AREA, &region(0x2000_0800, 0x800, 0)));
    assert!(
        !area_holds(&AREA, &region(0x1FFF_FF00, 0x200, 0)),
        "starts below"
    );
    assert!(
        !area_holds(&AREA, &region(0x2000_0F00, 0x200, 0)),
        "ends above"
    );
    assert!(
        !area_holds(&AREA, &region(0x2000_1000, 0x100, 0)),
        "after the area"
    );
}

/// A region of no bytes, and a region or an area that passes the end of the address space, is not
/// held.
/// @relation(SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn an_empty_or_wrapping_region_is_not_held() {
    let whole = Area {
        base: 0,
        size: u32::MAX,
    };
    assert!(!area_holds(&AREA, &region(0x2000_0000, 0, 0)), "no bytes");
    assert!(!area_holds(&whole, &region(0xFFFF_FF00, 0x200, 0)), "wraps");
    let wrapping = Area {
        base: 0xFFFF_F000,
        size: 0x2000,
    };
    assert!(!area_holds(&wrapping, &region(0xFFFF_F000, 0x100, 0)));
}

const UART: Area = Area {
    base: 0x4000_4000,
    size: 0x1000,
};
const FLASH_INTERFACE: Area = Area {
    base: 0x4002_2000,
    size: 0x400,
};
const FACTORY: Area = Area {
    base: 0x1FFF_7500,
    size: 0x100,
};

/// The areas of the pure checks: one of each kind.
fn areas() -> TaskAreas<'static> {
    TaskAreas {
        memory: &[AREA],
        chip: DeviceAreas {
            all: &[UART],
            safety: &[FLASH_INTERFACE],
            read_only: &[FACTORY],
        },
        board: DeviceAreas::NONE,
    }
}

/// A memory region must lie in a task memory area, and a device region in a peripheral area; a
/// device region in task memory and a memory region over a peripheral are both refused.
/// @relation(SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn each_kind_of_region_needs_an_area_of_its_kind() {
    let areas = areas();
    let data = region(0x2000_0000, 0x100, REGION_READ | REGION_WRITE);
    let shared = region(
        0x2000_0100,
        0x100,
        REGION_READ | REGION_WRITE | REGION_SHARED,
    );
    let uart = region(
        UART.base,
        UART.size,
        REGION_READ | REGION_WRITE | REGION_DEVICE,
    );
    for safety_task in [true, false] {
        assert!(region_permitted(&data, safety_task, &areas));
        assert!(region_permitted(&shared, safety_task, &areas));
        assert!(region_permitted(&uart, safety_task, &areas));
        let device_in_memory = region(0x2000_0000, 0x100, REGION_READ | REGION_DEVICE);
        assert!(!region_permitted(&device_in_memory, safety_task, &areas));
        let memory_over_uart = region(UART.base, UART.size, REGION_READ | REGION_WRITE);
        assert!(!region_permitted(&memory_over_uart, safety_task, &areas));
    }
}

/// With no peripheral area, the default of a chip layer, each device region is refused.
/// @relation(SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn with_no_peripheral_area_each_device_region_is_refused() {
    let none = TaskAreas {
        memory: &[AREA],
        chip: DeviceAreas {
            all: &[],
            safety: &[],
            read_only: &[],
        },
        board: DeviceAreas::NONE,
    };
    let uart = region(UART.base, UART.size, REGION_READ | REGION_DEVICE);
    assert!(!region_permitted(&uart, true, &none));
}

/// A device region in an area of a safety task is permitted to a safety task only, with each access
/// (SPH-PORT-105).
/// @relation(SPH-SHIM-072, SPH-PORT-105, scope=function, role=Verifies)
#[test]
fn an_area_of_a_safety_task_is_permitted_to_a_safety_task_only() {
    let areas = areas();
    for attributes in [
        REGION_READ | REGION_DEVICE,
        REGION_READ | REGION_WRITE | REGION_DEVICE,
    ] {
        let flash = region(FLASH_INTERFACE.base, FLASH_INTERFACE.size, attributes);
        assert!(region_permitted(&flash, true, &areas));
        assert!(!region_permitted(&flash, false, &areas));
    }
    let memory_over_flash = region(
        FLASH_INTERFACE.base,
        FLASH_INTERFACE.size,
        REGION_READ | REGION_WRITE,
    );
    assert!(!region_permitted(&memory_over_flash, true, &areas));
}

/// A device region in a read-only area is permitted to each task when it grants no write access,
/// and to no task when it grants write access (SPH-PORT-107).
/// @relation(SPH-SHIM-072, SPH-PORT-107, scope=function, role=Verifies)
#[test]
fn a_read_only_area_is_permitted_without_write_access_only() {
    let areas = areas();
    let read = region(FACTORY.base, FACTORY.size, REGION_READ | REGION_DEVICE);
    let write = region(
        FACTORY.base,
        FACTORY.size,
        REGION_READ | REGION_WRITE | REGION_DEVICE,
    );
    for safety_task in [true, false] {
        assert!(region_permitted(&read, safety_task, &areas));
        assert!(!region_permitted(&write, safety_task, &areas));
    }
}

/// A device region that passes the end of an area of each kind is refused: it lies in no area.
/// @relation(SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn a_device_region_past_an_area_is_refused() {
    let areas = areas();
    for area in [UART, FLASH_INTERFACE, FACTORY] {
        let past = region(area.base, area.size * 2, REGION_READ | REGION_DEVICE);
        assert!(
            !region_permitted(&past, true, &areas),
            "0x{:08x}",
            area.base
        );
    }
}

/// A restricted area refuses a region that a wider peripheral area also holds: a QM region over a
/// peripheral window that covers a block of a safety task, and a write region over a window that
/// covers factory data, are both refused (SPH-PORT-105, SPH-PORT-107).
/// @relation(SPH-SHIM-072, SPH-PORT-105, SPH-PORT-107, scope=function, role=Verifies)
#[test]
fn a_restricted_area_wins_over_a_peripheral_area_that_covers_it() {
    let window = Area {
        base: 0x4002_0000,
        size: 0x4000,
    };
    let factory_window = Area {
        base: 0x1FFF_7000,
        size: 0x1000,
    };
    let areas = TaskAreas {
        memory: &[AREA],
        chip: DeviceAreas {
            all: &[window, factory_window],
            safety: &[FLASH_INTERFACE],
            read_only: &[FACTORY],
        },
        board: DeviceAreas::NONE,
    };
    let over_flash = region(
        window.base,
        window.size,
        REGION_READ | REGION_WRITE | REGION_DEVICE,
    );
    assert!(!region_permitted(&over_flash, false, &areas), "a QM task");
    assert!(region_permitted(&over_flash, true, &areas), "a safety task");
    let part_of_flash = region(0x4002_2200, 0x400, REGION_READ | REGION_DEVICE);
    assert!(
        !region_permitted(&part_of_flash, false, &areas),
        "a region that shares part of the block"
    );
    let beside_flash = region(
        0x4002_0000,
        0x2000,
        REGION_READ | REGION_WRITE | REGION_DEVICE,
    );
    assert!(
        region_permitted(&beside_flash, false, &areas),
        "a region that ends where the block starts"
    );
    let over_factory = region(
        factory_window.base,
        factory_window.size,
        REGION_READ | REGION_WRITE | REGION_DEVICE,
    );
    assert!(
        !region_permitted(&over_factory, true, &areas),
        "write access"
    );
    let read_factory = region(
        factory_window.base,
        factory_window.size,
        REGION_READ | REGION_DEVICE,
    );
    assert!(
        region_permitted(&read_factory, false, &areas),
        "read access"
    );
}

/// An area and a range overlap only when they share a byte. A range or an area of zero bytes shares
/// none, and a range that ends where the area starts, or starts where it ends, shares none.
/// @relation(SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn an_area_overlaps_a_range_only_when_they_share_a_byte() {
    assert!(area_overlaps(&AREA, 0x2000_0000, 1));
    assert!(
        area_overlaps(&AREA, 0x1FFF_FFFF, 2),
        "the last byte of the range"
    );
    assert!(
        area_overlaps(&AREA, 0x2000_0FFF, 0x100),
        "the last byte of the area"
    );
    assert!(
        area_overlaps(&AREA, 0x1000_0000, 0x2000_0000),
        "the range covers the area"
    );
    assert!(
        !area_overlaps(&AREA, 0x1FFF_FF00, 0x100),
        "ends where the area starts"
    );
    assert!(
        !area_overlaps(&AREA, 0x2000_1000, 0x100),
        "starts where the area ends"
    );
    assert!(!area_overlaps(&AREA, 0x2000_0000, 0), "no bytes");
    let empty = Area {
        base: 0x2000_0000,
        size: 0,
    };
    assert!(!area_overlaps(&empty, 0x2000_0000, 0x100), "an empty area");
}

/// The constant check of the kernel build finds a range when one area of a list shares a byte with
/// it (SPH-BLD-059).
/// @relation(SPH-BLD-059, scope=function, role=Verifies)
#[test]
fn a_list_overlaps_a_range_when_one_area_shares_a_byte() {
    const { assert!(areas_overlap(&[UART, FACTORY], 0x1FFF_7400, 0x200)) };
    assert!(!areas_overlap(&[UART, FACTORY], 0x1FFF_7400, 0x100));
    assert!(!areas_overlap(&[], UART.base, UART.size));
}

/// The constant check of the kernel build finds a range only when one area holds each byte of it
/// (SPH-BLD-059).
/// @relation(SPH-BLD-059, scope=function, role=Verifies)
#[test]
fn a_range_is_held_only_when_one_area_holds_each_byte() {
    const { assert!(areas_hold(&[UART, FACTORY], 0x1FFF_7500, 0x100)) };
    assert!(areas_hold(&[UART, FACTORY], UART.base, UART.size));
    assert!(!areas_hold(&[UART, FACTORY], UART.base, UART.size + 1));
    assert!(!areas_hold(&[], UART.base, UART.size));
    let touching = [
        Area {
            base: 0x4000_0000,
            size: 0x1000,
        },
        Area {
            base: 0x4000_1000,
            size: 0x1000,
        },
    ];
    assert!(
        !areas_hold(&touching, 0x4000_0800, 0x1000),
        "two areas that touch hold no range that crosses them"
    );
}

fn boot_with_task_regions(
    task: Vec<RegionEntry>,
) -> ShimCore<'static, 'static, ModelArch, ModelChip> {
    boot_with_task(qm(), task)
}

fn boot_with_task(
    spec: Spec,
    task: Vec<RegionEntry>,
) -> ShimCore<'static, 'static, ModelArch, ModelChip> {
    let bytes = table_of(
        &[
            (safety(), regions_of(0).to_vec(), STACK_BYTES),
            (spec, task, STACK_BYTES),
        ],
        &[],
    );
    let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
    ShimCore::boot(
        make_state(),
        bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ModelChip::new(),
    )
}

fn no_task_ran(shim: &ShimCore<'_, '_, ModelArch, ModelChip>) -> bool {
    !shim
        .arch()
        .actions
        .iter()
        .any(|action| matches!(action, Action::Select(Some(_))))
}

/// A table whose regions lie in the task areas and in the peripheral areas boots.
/// @relation(SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn regions_inside_the_areas_boot() {
    let mut task = regions_of(1).to_vec();
    task.push(region(
        MODEL_PERIPHERAL_AREAS[1].base,
        0x1000,
        REGION_READ | REGION_WRITE | REGION_DEVICE,
    ));
    let shim = boot_with_task_regions(task);
    assert!(!shim.halted());
}

/// A memory region outside each task area, for example over the kernel data, enters the safe state
/// before a task runs and before the chip layer prepares a peripheral.
/// @relation(SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn a_memory_region_outside_the_task_areas_enters_the_safe_state() {
    for base in [0x1000_0000, MEMORY_BASE - 0x1000, 0x3000_0000] {
        let mut task = regions_of(1).to_vec();
        task.push(region(base, 0x1000, REGION_READ | REGION_WRITE));
        let shim = boot_with_task_regions(task);
        assert!(shim.halted(), "a region at 0x{base:08x}");
        assert!(shim.chip().safe);
        assert!(no_task_ran(&shim));
        assert!(
            !shim
                .chip()
                .actions
                .iter()
                .any(|action| matches!(action, Action::Prepare(_))),
            "no peripheral is prepared"
        );
    }
}

/// A device region outside each peripheral area that the chip layer permits, for example over a
/// register block of the chip layer, enters the safe state before a task runs.
/// @relation(SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn a_device_region_outside_the_peripheral_areas_enters_the_safe_state() {
    for (base, size) in [
        (0x4000_2000, 0x1000),
        (0x4000_4000, 0x2000),
        (0x5802_4400, 0x400),
    ] {
        let mut task = regions_of(1).to_vec();
        task.push(region(
            base,
            size,
            REGION_READ | REGION_WRITE | REGION_DEVICE,
        ));
        let shim = boot_with_task_regions(task);
        assert!(shim.halted(), "a device region at 0x{base:08x}");
        assert!(no_task_ran(&shim));
    }
}

/// With no task area, as when a kernel gives none, each table with a task enters the safe state.
/// @relation(SPH-SHIM-072, scope=function, role=Verifies)
#[test]
fn with_no_task_area_each_task_enters_the_safe_state() {
    let bytes = table_of(&[(safety(), regions_of(0).to_vec(), STACK_BYTES)], &[]);
    let shim = ShimCore::boot(
        make_state(),
        &bytes,
        &BootAreas {
            memory: &[],
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ModelChip::new(),
    );
    assert!(shim.halted());
    assert!(no_task_ran(&shim));
}

/// A task with a device region in the safety area of the model chip boots when it is a safety task,
/// and enters the safe state before a task runs when it is a QM task (SPH-PORT-105).
/// @relation(SPH-SHIM-072, SPH-PORT-105, scope=function, role=Verifies)
#[test]
fn a_qm_task_in_an_area_of_a_safety_task_enters_the_safe_state() {
    let area = MODEL_SAFETY_AREAS[0];
    let mut task = regions_of(1).to_vec();
    task.push(region(
        area.base,
        area.size,
        REGION_READ | REGION_WRITE | REGION_DEVICE,
    ));
    let shim = boot_with_task(safety(), task.clone());
    assert!(!shim.halted(), "a safety task owns the block");
    let shim = boot_with_task(qm(), task);
    assert!(shim.halted(), "a QM task owns the block");
    assert!(no_task_ran(&shim));
}

/// A device region in the read-only area of the model chip boots without write access, and enters
/// the safe state before a task runs with write access (SPH-PORT-107).
/// @relation(SPH-SHIM-072, SPH-PORT-107, scope=function, role=Verifies)
#[test]
fn a_write_region_in_a_read_only_area_enters_the_safe_state() {
    let area = MODEL_READ_ONLY_AREAS[0];
    for (attributes, halts) in [
        (REGION_READ | REGION_DEVICE, false),
        (REGION_READ | REGION_WRITE | REGION_DEVICE, true),
    ] {
        let mut task = regions_of(1).to_vec();
        task.push(region(area.base, area.size, attributes));
        let shim = boot_with_task_regions(task);
        assert_eq!(shim.halted(), halts, "attributes 0x{attributes:x}");
        if halts {
            assert!(no_task_ran(&shim));
        }
    }
}

/// The areas of the model chip and the model task areas.
fn model_areas() -> TaskAreas<'static> {
    TaskAreas {
        memory: &MODEL_TASK_AREAS,
        chip: DeviceAreas {
            all: &MODEL_PERIPHERAL_AREAS,
            safety: &MODEL_SAFETY_AREAS,
            read_only: &MODEL_READ_ONLY_AREAS,
        },
        board: DeviceAreas::NONE,
    }
}

/// Sets the region range of task `task` in the encoded table `bytes`.
fn set_region_range(bytes: &mut [u8], task: usize, first: u8, count: u8) {
    let record = HEADER_LEN + task * TASK_LEN;
    bytes[record + FIRST_REGION_OFFSET] = first;
    bytes[record + TASK_REGION_COUNT_OFFSET] = count;
}

/// A region record in an area of a safety task is refused when a QM task also holds it, and when no
/// task holds it: the band of each task that holds a record decides (SPH-PORT-105).
/// @relation(SPH-SHIM-072, SPH-PORT-105, scope=function, role=Verifies)
#[test]
fn a_record_of_a_safety_area_needs_safety_tasks_only() {
    let area = MODEL_SAFETY_AREAS[0];
    let flash = region(
        area.base,
        area.size,
        REGION_READ | REGION_WRITE | REGION_DEVICE,
    );
    let mut supervisor = regions_of(0).to_vec();
    supervisor.push(flash);
    let mut bytes = table_of(
        &[
            (safety(), supervisor, STACK_BYTES),
            (qm(), regions_of(1).to_vec(), STACK_BYTES),
        ],
        &[],
    );
    let table = Table::parse(&bytes).expect("the table parses");
    assert!(table_regions_permitted(&table, &model_areas()));
    // The QM task holds its own regions and the record of the block of the supervisor.
    set_region_range(&mut bytes, 1, 2, 3);
    let table = Table::parse(&bytes).expect("the table parses");
    assert!(
        !table_regions_permitted(&table, &model_areas()),
        "a QM task holds the record"
    );
    // The supervisor no longer holds the record, and no task holds it.
    set_region_range(&mut bytes, 0, 0, 2);
    set_region_range(&mut bytes, 1, 3, 2);
    let table = Table::parse(&bytes).expect("the table parses");
    assert!(
        !table_regions_permitted(&table, &model_areas()),
        "no task holds the record"
    );
}

/// A parameter page of a board: a task memory area of a safety task (SPH-PORT-111).
const PAGES: Area = Area {
    base: 0x0800_9000,
    size: 0x1000,
};
/// A record of a board that its owner reads and does not write (SPH-PORT-111).
const RECORD: Area = Area {
    base: 0x0801_9F00,
    size: 0x100,
};

/// The areas of the pure checks, with the two task memory areas of a board.
fn areas_with_board() -> TaskAreas<'static> {
    TaskAreas {
        board: DeviceAreas {
            all: &[PAGES, RECORD],
            safety: &[PAGES],
            read_only: &[RECORD],
        },
        ..areas()
    }
}

/// A device region over a task memory area of the board is permitted, and with no board area it is
/// refused (SPH-SHIM-072, SPH-PORT-111).
/// @relation(SPH-SHIM-072, SPH-PORT-111, scope=function, role=Verifies)
#[test]
fn a_device_region_in_a_board_area_is_permitted() {
    let read = region(RECORD.base, RECORD.size, REGION_READ | REGION_DEVICE);
    assert!(region_permitted(&read, false, &areas_with_board()));
    assert!(!region_permitted(&read, false, &areas()), "no board area");
    let past = region(RECORD.base, RECORD.size * 2, REGION_READ | REGION_DEVICE);
    assert!(!region_permitted(&past, true, &areas_with_board()));
    let memory = region(RECORD.base, RECORD.size, REGION_READ);
    assert!(
        !region_permitted(&memory, true, &areas_with_board()),
        "a region that is not a device region needs a task memory area"
    );
}

/// A board area of a safety task is permitted to a safety task only, as an area of a safety task of
/// the chip layer is (SPH-SHIM-072, SPH-PORT-111).
/// @relation(SPH-SHIM-072, SPH-PORT-111, scope=function, role=Verifies)
#[test]
fn a_board_area_of_a_safety_task_is_permitted_to_a_safety_task_only() {
    let pages = region(
        PAGES.base,
        PAGES.size,
        REGION_READ | REGION_WRITE | REGION_DEVICE,
    );
    assert!(region_permitted(&pages, true, &areas_with_board()));
    assert!(!region_permitted(&pages, false, &areas_with_board()));
    let part = region(PAGES.base + 0x800, 0x800, REGION_READ | REGION_DEVICE);
    assert!(
        !region_permitted(&part, false, &areas_with_board()),
        "a part of the area"
    );
}

/// A read-only board area is permitted without write access only, as a read-only area of the chip
/// layer is (SPH-SHIM-072, SPH-PORT-111).
/// @relation(SPH-SHIM-072, SPH-PORT-111, scope=function, role=Verifies)
#[test]
fn a_read_only_board_area_is_permitted_without_write_access_only() {
    let write = region(
        RECORD.base,
        RECORD.size,
        REGION_READ | REGION_WRITE | REGION_DEVICE,
    );
    for safety_task in [true, false] {
        assert!(!region_permitted(&write, safety_task, &areas_with_board()));
    }
}

/// A board area of a kind refuses a region that a chip area holds too: the kinds of the board apply
/// whatever other area holds the region (SPH-SHIM-072, SPH-PORT-111).
/// @relation(SPH-SHIM-072, SPH-PORT-111, scope=function, role=Verifies)
#[test]
fn a_board_kind_wins_over_a_chip_area_that_covers_it() {
    let window = Area {
        base: 0x0800_0000,
        size: 0x4_0000,
    };
    let base = areas_with_board();
    let areas = TaskAreas {
        chip: DeviceAreas {
            all: &[window],
            ..base.chip
        },
        ..base
    };
    let over_pages = region(PAGES.base, PAGES.size, REGION_READ | REGION_DEVICE);
    assert!(!region_permitted(&over_pages, false, &areas), "a QM task");
    let over_record = region(
        RECORD.base,
        RECORD.size,
        REGION_READ | REGION_WRITE | REGION_DEVICE,
    );
    assert!(
        !region_permitted(&over_record, true, &areas),
        "write access"
    );
}

/// The areas of the chip layer and the task memory areas of the board follow one rule: an area of
/// each kind holds a device region, whether or not the list of all the areas states it, and the kind
/// then decides (SPH-SHIM-072, SPH-PORT-111).
/// @relation(SPH-SHIM-072, SPH-PORT-111, scope=function, role=Verifies)
#[test]
fn an_area_of_each_kind_holds_a_region_on_each_side() {
    let only_kinds = DeviceAreas {
        all: &[],
        safety: &[PAGES],
        read_only: &[RECORD],
    };
    let on_chip = TaskAreas {
        memory: &[AREA],
        chip: only_kinds,
        board: DeviceAreas::NONE,
    };
    let on_board = TaskAreas {
        memory: &[AREA],
        chip: DeviceAreas::NONE,
        board: only_kinds,
    };
    let over_pages = region(PAGES.base, PAGES.size, REGION_READ | REGION_DEVICE);
    let over_record = region(RECORD.base, RECORD.size, REGION_READ | REGION_DEVICE);
    for areas in [on_chip, on_board] {
        assert!(region_permitted(&over_pages, true, &areas), "a safety task");
        assert!(!region_permitted(&over_pages, false, &areas), "a QM task");
        assert!(region_permitted(&over_record, false, &areas), "read access");
    }
}

/// A safety task with a device region over a board area of a safety task boots, and a QM task with
/// that region enters the safe state before a task runs (SPH-SHIM-072, SPH-PORT-111).
/// @relation(SPH-SHIM-072, SPH-PORT-111, scope=function, role=Verifies)
#[test]
fn the_boot_applies_the_kinds_of_the_board_areas() {
    let board = DeviceAreas {
        all: &[PAGES],
        safety: &[PAGES],
        read_only: &[],
    };
    for (spec, halts) in [(safety(), false), (qm(), true)] {
        let mut task = regions_of(1).to_vec();
        task.push(region(
            PAGES.base,
            PAGES.size,
            REGION_READ | REGION_WRITE | REGION_DEVICE,
        ));
        let bytes = table_of(
            &[
                (safety(), regions_of(0).to_vec(), STACK_BYTES),
                (spec, task, STACK_BYTES),
            ],
            &[],
        );
        let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        let shim = ShimCore::boot(
            make_state(),
            bytes,
            &BootAreas {
                memory: &MODEL_TASK_AREAS,
                board,
            },
            ModelArch::new(8),
            ModelChip::new(),
        );
        assert_eq!(shim.halted(), halts);
        if halts {
            assert!(no_task_ran(&shim));
        }
    }
}
