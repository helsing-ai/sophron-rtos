// @relation(SPH-SHIM-004, SPH-SHIM-006, SPH-SHIM-010, SPH-STK-010, SPH-SHIM-026, SPH-SHIM-043, SPH-PROC-060, SPH-SHIM-072, SPH-SHIM-081, SPH-PORT-111, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The checks of the shim core on region records: a task buffer against the regions of the task
//! (SPH-SHIM-010), the start point of a task (SPH-SHIM-006), and the regions to set to zero at boot
//! (SPH-SHIM-004), and the areas that a region of a task may lie in (SPH-SHIM-072).

use crate::target::{Area, Stack};
use hs_sophron_table::{REGION_DEVICE, REGION_EXECUTE, REGION_SHARED, REGION_WRITE, RegionEntry};
use hs_sophron_task::Span;

/// Tells whether a region holds every byte of a buffer. A buffer of zero bytes is held by every
/// region; a buffer or a region whose range wraps past the end of the address space holds nothing.
///
/// The function compares each start with the room above it, and does not call `checked_add`,
/// because the F\* library of the hax pin gives no model of `checked_add` (SPH-PROC-060). After the
/// compare, no sum wraps.
#[cfg_attr(hax, hax_lib::ensures(|result| result == (buffer.len == 0 || holds(region, buffer))))]
pub fn contains(region: &RegionEntry, buffer: &Span) -> bool {
    if buffer.len == 0 {
        return true;
    }
    let len = u32::from(buffer.len);
    let buffer_wraps = buffer.addr > u32::MAX.wrapping_sub(len);
    let region_wraps = region.base > u32::MAX.wrapping_sub(region.size);
    if buffer_wraps || region_wraps {
        return false;
    }
    let buffer_end = buffer.addr.wrapping_add(len);
    let region_end = region.base.wrapping_add(region.size);
    buffer.addr >= region.base && buffer_end <= region_end
}

/// Tells whether one region of `regions` with all the `access` attribute bits holds the buffer. A
/// region shared with another bus initiator holds no buffer: a bus master can change it during the
/// copy of the kernel (SPH-SHIM-026).
///
/// The loop runs over an index and looks at each region, so that hax extracts it and F\* proves the
/// check for a list of every length (SPH-PROC-060).
#[cfg_attr(hax, hax_lib::ensures(|result| hax_lib::implies(buffer.len == 0, result)
    & hax_lib::implies(
        buffer.len != 0 && result,
        hax_lib::exists(|index: usize| granted_at(regions, buffer, access, index)),
    )
    & hax_lib::implies(
        !result,
        hax_lib::forall(|index: usize| !granted_at(regions, buffer, access, index)),
    )))]
pub fn in_regions(regions: &[RegionEntry], buffer: &Span, access: u32) -> bool {
    if buffer.len == 0 {
        return true;
    }
    let mut found = false;
    for index in 0..regions.len() {
        #[cfg(hax)]
        hax_lib::loop_invariant!(|index: usize| hax_lib::implies(
            found,
            hax_lib::exists(|at: usize| granted_at(regions, buffer, access, at)),
        ) & hax_lib::implies(
            !found,
            hax_lib::forall(|at: usize| at >= index || !granted_at(regions, buffer, access, at)),
        ));
        let Some(region) = regions.get(index) else {
            continue;
        };
        let shared = region.attributes & REGION_SHARED != 0;
        let granted = region.attributes & access == access && !shared;
        found = found || (granted && contains(region, buffer));
    }
    found
}

/// Tells whether each byte of a buffer of one byte or more is inside a region, and neither range
/// passes the end of the 32-bit address space (SPH-PROC-060). The sums are in `u64`, where no sum of
/// two `u32` values wraps.
#[cfg(hax)]
fn holds(region: &RegionEntry, buffer: &Span) -> bool {
    let base = u64::from(region.base);
    let region_end = base.wrapping_add(u64::from(region.size));
    let addr = u64::from(buffer.addr);
    let buffer_end = addr.wrapping_add(u64::from(buffer.len));
    let limit = u64::from(u32::MAX);
    addr >= base && buffer_end <= region_end && region_end <= limit && buffer_end <= limit
}

/// Tells whether region `index` of `regions` grants the buffer (SPH-PROC-060): the region is in
/// the list, has each bit of `access`, does not have the shared attribute, and holds each byte of
/// the buffer.
#[cfg(hax)]
fn granted_at(regions: &[RegionEntry], buffer: &Span, access: u32, index: usize) -> bool {
    let Some(region) = regions.get(index) else {
        return false;
    };
    let shared = region.attributes & REGION_SHARED != 0;
    region.attributes & access == access && !shared && holds(region, buffer)
}

/// Where a task starts: its entry point and the top of its stack (SPH-SHIM-006).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartPoint {
    /// The address of the first instruction: the base of the code region.
    pub entry: u32,
    /// The stack: the base of the data region, and the base plus the stack size.
    pub stack: Stack,
}

/// The alignment of the stack pointer at the entry of a task.
const STACK_ALIGNMENT: u32 = 8;

/// Gives the start point of a task from its first two region records and its stack size, or `None`
/// when the code region does not grant execute access, the data region does not grant write
/// access, the stack does not fit in the data region or is smaller than `frame_bytes`, or the top
/// of the stack is not aligned to 8 bytes (SPH-SHIM-006).
pub fn start_point(
    code: &RegionEntry,
    data: &RegionEntry,
    stack_bytes: u32,
    frame_bytes: u32,
) -> Option<StartPoint> {
    let executable = code.attributes & REGION_EXECUTE != 0;
    let writable = data.attributes & REGION_WRITE != 0;
    let fits = stack_bytes <= data.size && stack_bytes >= frame_bytes;
    let Some(stack_top) = data.base.checked_add(stack_bytes) else {
        return None;
    };
    let aligned = stack_top.checked_rem(STACK_ALIGNMENT) == Some(0);
    if !(executable && writable && fits && aligned) {
        return None;
    }
    Some(StartPoint {
        entry: code.base,
        stack: Stack {
            base: data.base,
            top: stack_top,
        },
    })
}

/// Tells whether the shim core sets a region to zero at boot: it grants write access and it is not
/// a device region (SPH-SHIM-004).
pub fn zeroed_at_boot(region: &RegionEntry) -> bool {
    let writable = region.attributes & REGION_WRITE != 0;
    let device = region.attributes & REGION_DEVICE != 0;
    writable && !device
}

/// Tells whether the shim core sets a region of a restarted task to zero because it is shared with
/// another task or a bus master: it grants write access, it has the shared attribute, and it is not
/// a device region (SPH-SHIM-043).
pub fn zeroed_at_restart(region: &RegionEntry) -> bool {
    let shared = region.attributes & REGION_SHARED != 0;
    zeroed_at_boot(region) && shared
}

/// Tells whether `area` holds each byte of `region`. A region of zero bytes, an area or a region
/// that passes the end of the address space, holds nothing (SPH-SHIM-072).
pub const fn area_holds(area: &Area, region: &RegionEntry) -> bool {
    let region_wraps = region.base > u32::MAX.wrapping_sub(region.size);
    let area_wraps = area.base > u32::MAX.wrapping_sub(area.size);
    if region.size == 0 || region_wraps || area_wraps {
        return false;
    }
    let region_end = region.base.wrapping_add(region.size);
    let area_end = area.base.wrapping_add(area.size);
    region.base >= area.base && region_end <= area_end
}

/// Tells whether the task that ran may continue after a double error of the flash ECC at
/// `address` (SPH-SHIM-081): the address lies in one of `regions`, the regions of the running task,
/// and in none of `images`, the kernel image, each task image and the image table. A report with no
/// address gives false, so that the shim core enters the safe state.
pub fn continues_after_flash_error(
    address: Option<u32>,
    regions: &[RegionEntry],
    images: &[Area],
) -> bool {
    let Some(address) = address else {
        return false;
    };
    let byte = RegionEntry {
        base: address,
        size: 1,
        attributes: 0,
    };
    let mut in_task = false;
    for region in regions {
        let area = Area {
            base: region.base,
            size: region.size,
        };
        in_task = in_task || area_holds(&area, &byte);
    }
    let mut in_image = false;
    for image in images {
        in_image = in_image || area_holds(image, &byte);
    }
    in_task && !in_image
}

/// The areas that a device region of a task may lie in, with their kinds. The chip layer gives one
/// set (SPH-PORT-105, SPH-PORT-107), and the board declares another (SPH-PORT-111). The shim core
/// checks a device region against each set with one rule (SPH-SHIM-072).
#[derive(Clone, Copy, Debug)]
pub struct DeviceAreas<'areas> {
    /// The areas that a task may own. An area of `safety` or `read_only` also holds a region,
    /// whether or not this list states it.
    pub all: &'areas [Area],
    /// The areas that a safety task only may own.
    pub safety: &'areas [Area],
    /// The areas that a task may read and not write.
    pub read_only: &'areas [Area],
}

impl DeviceAreas<'_> {
    /// No area: a chip layer or a board that states none.
    pub const NONE: DeviceAreas<'static> = DeviceAreas {
        all: &[],
        safety: &[],
        read_only: &[],
    };
}

/// The areas that the kernel of a board gives the shim core at boot: the task memory areas that the
/// family gives the core, and the task memory areas of the board (SPH-SHIM-072, SPH-PORT-111).
#[derive(Clone, Copy, Debug)]
pub struct BootAreas<'areas> {
    /// The task memory areas of the core, from the family declaration (SPH-BLD-057).
    pub memory: &'areas [Area],
    /// The task memory areas of the board, with their kinds (SPH-BLD-062).
    pub board: DeviceAreas<'areas>,
}

/// The areas that a region of a task may lie in (SPH-SHIM-072).
#[derive(Clone, Copy, Debug)]
pub struct TaskAreas<'areas> {
    /// The task memory areas of the core.
    pub memory: &'areas [Area],
    /// The areas of the chip layer that a device region may lie in (SPH-PORT-105, SPH-PORT-107).
    pub chip: DeviceAreas<'areas>,
    /// The task memory areas of the board, with their kinds (SPH-PORT-111).
    pub board: DeviceAreas<'areas>,
}

/// Tells whether a region of a task lies inside an area that the task may reach (SPH-SHIM-072).
/// A region that is not a device region lies inside a task memory area. A device region lies inside
/// an area of the chip layer or a task memory area of the board, and shares no byte with an area of
/// a safety task of either when `safety_task` is false, or with a read-only area of either when it
/// grants write access (SPH-PORT-111). The restricted areas refuse the region whatever other area
/// holds it, so the lists may overlap.
pub fn region_permitted(region: &RegionEntry, safety_task: bool, areas: &TaskAreas<'_>) -> bool {
    let (base, size) = (region.base, region.size);
    let device = region.attributes & REGION_DEVICE != 0;
    if !device {
        return areas_hold(areas.memory, base, size);
    }
    if refused(region, safety_task, &areas.chip) || refused(region, safety_task, &areas.board) {
        return false;
    }
    held(&areas.chip, base, size) || held(&areas.board, base, size)
}

/// Tells whether a device region shares a byte with an area of `areas.safety` and `safety_task` is
/// false, or shares a byte with an area of `areas.read_only` and grants write access (SPH-SHIM-072).
/// The check of the chip areas and the check of the board areas call it, so one copy serves both.
#[inline(never)]
fn refused(region: &RegionEntry, safety_task: bool, areas: &DeviceAreas<'_>) -> bool {
    let writable = region.attributes & REGION_WRITE != 0;
    let in_safety = areas_overlap(areas.safety, region.base, region.size);
    let in_read_only = areas_overlap(areas.read_only, region.base, region.size);
    (in_safety && !safety_task) || (in_read_only && writable)
}

/// Tells whether an area of `areas`, of each kind, holds each byte of the `size` bytes at `base`
/// (SPH-SHIM-072). The check of the chip areas and the check of the board areas call it, so one copy
/// serves both.
#[inline(never)]
fn held(areas: &DeviceAreas<'_>, base: u32, size: u32) -> bool {
    areas_hold(areas.all, base, size)
        || areas_hold(areas.safety, base, size)
        || areas_hold(areas.read_only, base, size)
}

/// Tells whether an area of `areas` holds each byte of the `size` bytes at `base`. The kernel build
/// also evaluates it in a constant for each peripheral of the manifest (SPH-BLD-059). The boot check
/// calls it for each kind of area, so one copy serves each call.
#[inline(never)]
pub const fn areas_hold(areas: &[Area], base: u32, size: u32) -> bool {
    let range = RegionEntry {
        base,
        size,
        attributes: 0,
    };
    let mut rest = areas;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one area of `areas`.
    while let Some((area, tail)) = rest.split_first() {
        if area_holds(area, &range) {
            return true;
        }
        rest = tail;
    }
    false
}

/// Tells whether `area` and the `size` bytes at `base` share a byte. An area or a range of zero bytes
/// shares none. A range that passes the end of the address space does not wrap to address 0;
/// [`area_holds`] holds no such range, so the shim core refuses it.
pub const fn area_overlaps(area: &Area, base: u32, size: u32) -> bool {
    if area.size == 0 || size == 0 {
        return false;
    }
    // After each compare the difference does not wrap.
    if base >= area.base {
        return base.wrapping_sub(area.base) < area.size;
    }
    area.base.wrapping_sub(base) < size
}

/// Tells whether an area of `areas` shares a byte with the `size` bytes at `base`. The kernel build
/// also evaluates it in a constant for each peripheral of the manifest (SPH-BLD-059). One copy
/// serves each call.
#[inline(never)]
pub const fn areas_overlap(areas: &[Area], base: u32, size: u32) -> bool {
    let mut rest = areas;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one area of `areas`.
    while let Some((area, tail)) = rest.split_first() {
        if area_overlaps(area, base, size) {
            return true;
        }
        rest = tail;
    }
    false
}

#[cfg(kani)]
mod proofs;
