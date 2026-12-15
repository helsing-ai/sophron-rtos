// @relation(SPH-SHIM-006, SPH-SHIM-010, SPH-SHIM-026, SPH-SHIM-072, SPH-SHIM-081, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the region checks (HA-PANIC-EVIDENCE). A task controls the address and the
//! length of each buffer that it names in a system call, so the checks must hold for every value.
//! The harnesses compute each address in `u64`, where no sum of two `u32` values wraps.

use super::{
    DeviceAreas, TaskAreas, area_holds, area_overlaps, contains, continues_after_flash_error,
    in_regions, region_permitted, start_point,
};
use crate::target::Area;
use hs_sophron_table::{REGION_DEVICE, REGION_EXECUTE, REGION_SHARED, REGION_WRITE, RegionEntry};
use hs_sophron_task::Span;

/// The largest number of regions that the harness of `in_regions` gives. The check looks at each
/// region on its own, so a few regions show the rule for each.
const REGIONS: usize = 3;

fn any_region() -> RegionEntry {
    RegionEntry {
        base: kani::any(),
        size: kani::any(),
        attributes: kani::any(),
    }
}

fn any_span() -> Span {
    Span {
        addr: kani::any(),
        len: kani::any(),
    }
}

/// Tells whether each byte of a buffer is inside a region, and neither range passes the end of the
/// 32-bit address space.
fn inside(region: &RegionEntry, buffer: &Span) -> bool {
    let base = u64::from(region.base);
    let region_end = base + u64::from(region.size);
    let addr = u64::from(buffer.addr);
    let buffer_end = addr + u64::from(buffer.len);
    let limit = u64::from(u32::MAX);
    addr >= base && buffer_end <= region_end && region_end <= limit && buffer_end <= limit
}

/// For every region and buffer, `contains` does not panic. A buffer of zero bytes is held. A buffer
/// of one or more bytes is held exactly when each of its bytes is inside the region and neither
/// range wraps. Any byte of a held buffer is inside the region (SPH-SHIM-010).
/// @relation(SPH-SHIM-010, scope=function, role=Verifies)
#[kani::proof]
fn contains_holds_exactly_the_bytes_of_the_region() {
    let region = any_region();
    let buffer = any_span();
    let held = contains(&region, &buffer);
    if buffer.len == 0 {
        assert!(held);
        return;
    }
    assert_eq!(held, inside(&region, &buffer));
    let offset: u16 = kani::any();
    kani::assume(offset < buffer.len);
    let byte = u64::from(buffer.addr) + u64::from(offset);
    if held {
        assert!(byte >= u64::from(region.base));
        assert!(byte < u64::from(region.base) + u64::from(region.size));
    }
}

/// For every list of up to three regions, every buffer and every access mask, `in_regions` does not
/// panic. A buffer of one or more bytes is granted exactly when one region of the list has each bit
/// of the access, has no shared attribute, and holds each byte of the buffer (SPH-SHIM-010,
/// SPH-SHIM-026).
/// @relation(SPH-SHIM-010, SPH-SHIM-026, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(4)]
fn in_regions_grants_only_a_non_shared_region_with_the_access() {
    let regions = [any_region(), any_region(), any_region()];
    let count: usize = kani::any();
    kani::assume(count <= REGIONS);
    let buffer = any_span();
    let access: u32 = kani::any();
    let Some(list) = regions.get(..count) else {
        return;
    };
    let granted = in_regions(list, &buffer, access);
    if buffer.len == 0 {
        assert!(granted);
        return;
    }
    let mut expected = false;
    for region in list {
        let has_access = region.attributes & access == access;
        let shared = region.attributes & REGION_SHARED != 0;
        if has_access && !shared && inside(region, &buffer) {
            expected = true;
        }
    }
    assert_eq!(granted, expected);
    kani::cover!(granted, "a buffer is granted");
}

/// For every code region, data region, stack size and frame size, `start_point` does not panic. A
/// start point exists exactly when the code region grants execute access, the data region grants
/// write access, the stack fits in the data region and holds the frame, and the top of the stack is
/// a multiple of 8 with no wrap. A start point has the entry at the base of the code region, and a
/// stack from the base of the data region that ends inside it (SPH-SHIM-006).
/// @relation(SPH-SHIM-006, scope=function, role=Verifies)
#[kani::proof]
fn start_point_is_aligned_and_inside_the_data_region() {
    let code = any_region();
    let data = any_region();
    let stack_bytes: u32 = kani::any();
    let frame_bytes: u32 = kani::any();
    let start = start_point(&code, &data, stack_bytes, frame_bytes);
    let top = u64::from(data.base) + u64::from(stack_bytes);
    let expected = code.attributes & REGION_EXECUTE != 0
        && data.attributes & REGION_WRITE != 0
        && stack_bytes <= data.size
        && stack_bytes >= frame_bytes
        && top <= u64::from(u32::MAX)
        && top % 8 == 0;
    assert_eq!(start.is_some(), expected);
    let Some(point) = start else {
        return;
    };
    kani::cover!(true, "a start point exists");
    assert_eq!(point.entry, code.base);
    assert_eq!(point.stack.base, data.base);
    assert_eq!(u64::from(point.stack.top), top);
    assert_eq!(point.stack.top % 8, 0);
    assert!(point.stack.top >= point.stack.base);
    assert!(u64::from(point.stack.top) <= u64::from(data.base) + u64::from(data.size));
    assert!(point.stack.top - point.stack.base >= frame_bytes);
}

fn any_area() -> Area {
    Area {
        base: kani::any(),
        size: kani::any(),
    }
}

/// Tells whether an area holds each byte of a region of one byte or more, with no range past the
/// end of the 32-bit address space.
fn inside_area(area: &Area, region: &RegionEntry) -> bool {
    let base = u64::from(area.base);
    let area_end = base + u64::from(area.size);
    let start = u64::from(region.base);
    let region_end = start + u64::from(region.size);
    let limit = u64::from(u32::MAX);
    region.size != 0
        && start >= base
        && region_end <= area_end
        && area_end <= limit
        && region_end <= limit
}

/// For every area and every region, the check does not panic, and the area holds the region exactly
/// when each byte of the region is inside the area (SPH-SHIM-072).
/// @relation(SPH-SHIM-072, scope=function, role=Verifies)
#[kani::proof]
fn an_area_holds_exactly_the_regions_inside_it() {
    let region = any_region();
    let area = any_area();
    assert_eq!(area_holds(&area, &region), inside_area(&area, &region));
}

/// Tells whether one of two areas holds a region.
fn either_holds(areas: &[Area; 2], region: &RegionEntry) -> bool {
    area_holds(&areas[0], region) || area_holds(&areas[1], region)
}

/// Tells whether an area and a region share a byte: both hold one byte or more, and some address
/// is inside both, with no range past the end of the 32-bit address space wrapping to address 0.
fn share_a_byte(area: &Area, region: &RegionEntry) -> bool {
    let area_start = u64::from(area.base);
    let area_end = area_start + u64::from(area.size);
    let start = u64::from(region.base);
    let end = start + u64::from(region.size);
    area.size != 0 && region.size != 0 && start < area_end && area_start < end
}

/// For every area and every range, the check does not panic, and the two share a byte exactly when
/// some address is inside both (SPH-SHIM-072).
/// @relation(SPH-SHIM-072, scope=function, role=Verifies)
#[kani::proof]
fn an_area_overlaps_exactly_the_ranges_that_share_a_byte() {
    let region = any_region();
    let area = any_area();
    assert_eq!(
        area_overlaps(&area, region.base, region.size),
        share_a_byte(&area, &region)
    );
}

/// Tells whether one of two areas shares a byte with a region.
fn either_shares(areas: &[Area; 2], region: &RegionEntry) -> bool {
    share_a_byte(&areas[0], region) || share_a_byte(&areas[1], region)
}

/// For every region, every band and every two areas of each kind of the chip layer and of the board,
/// the check does not panic, and permits the region exactly when it may reach an area that holds it.
/// A region that is not a device region needs a task memory area. A device region needs an area of
/// any kind of the chip layer or of the board, and is refused when it shares a byte with an area of a
/// safety task of either and the task is not a safety task, or with a read-only area of either and it
/// grants write access, whatever other area holds it. One rule serves both sets of areas
/// (SPH-SHIM-072, SPH-PORT-111). The harnesses above prove
/// what `area_holds` and `area_overlaps` mean. The loops of the check go over slices, so the harness
/// bounds them at two areas and one exit.
/// @relation(SPH-SHIM-072, SPH-PORT-111, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(3)]
fn a_region_is_permitted_only_inside_an_area_of_its_kind() {
    let region = any_region();
    let safety_task: bool = kani::any();
    let memory = [any_area(), any_area()];
    let peripherals = [any_area(), any_area()];
    let safety = [any_area(), any_area()];
    let read_only = [any_area(), any_area()];
    let board_all = [any_area(), any_area()];
    let board_safety = [any_area(), any_area()];
    let board_read_only = [any_area(), any_area()];
    let areas = TaskAreas {
        memory: &memory,
        chip: DeviceAreas {
            all: &peripherals,
            safety: &safety,
            read_only: &read_only,
        },
        board: DeviceAreas {
            all: &board_all,
            safety: &board_safety,
            read_only: &board_read_only,
        },
    };
    let permitted = region_permitted(&region, safety_task, &areas);
    let device = region.attributes & REGION_DEVICE != 0;
    let writable = region.attributes & REGION_WRITE != 0;
    let expected = if device {
        let in_safety = either_shares(&safety, &region) || either_shares(&board_safety, &region);
        let in_read_only =
            either_shares(&read_only, &region) || either_shares(&board_read_only, &region);
        let refused = (!safety_task && in_safety) || (writable && in_read_only);
        let held = either_holds(&peripherals, &region)
            || either_holds(&safety, &region)
            || either_holds(&read_only, &region)
            || either_holds(&board_all, &region)
            || either_holds(&board_safety, &region)
            || either_holds(&board_read_only, &region);
        !refused && held
    } else {
        either_holds(&memory, &region)
    };
    assert_eq!(permitted, expected);
}

/// For every address, every two regions of the running task and every two image areas, the decision
/// does not panic, and lets the task continue exactly when a region holds the byte at the address and
/// no image area holds it. A report with no address never continues (SPH-SHIM-081). The loops go over
/// slices, so the harness bounds them at two entries.
/// @relation(SPH-SHIM-081, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(3)]
fn a_double_flash_error_continues_only_in_the_data_of_the_task() {
    let address: Option<u32> = kani::any();
    let regions = [any_region(), any_region()];
    let images = [any_area(), any_area()];
    let continues = continues_after_flash_error(address, &regions, &images);
    let Some(address) = address else {
        assert!(!continues);
        return;
    };
    let byte = RegionEntry {
        base: address,
        size: 1,
        attributes: 0,
    };
    let in_task = region_holds(&regions[0], &byte) || region_holds(&regions[1], &byte);
    let in_image = inside_area(&images[0], &byte) || inside_area(&images[1], &byte);
    assert_eq!(continues, in_task && !in_image);
}

/// Tells whether a region holds each byte of `byte`, by the model of [`inside_area`].
fn region_holds(region: &RegionEntry, byte: &RegionEntry) -> bool {
    let area = Area {
        base: region.base,
        size: region.size,
    };
    inside_area(&area, byte)
}
