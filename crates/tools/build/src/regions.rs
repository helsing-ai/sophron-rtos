// @relation(SPH-BLD-005, SPH-BLD-012, SPH-STK-010, SPH-BLD-018, SPH-DBG-061, SPH-BLD-025, SPH-BLD-030, SPH-MC-043, SPH-MC-013, SPH-PORT-100, SPH-BLD-059, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The region plan (SPH-BLD-005).
//!
//! The blocks that the manifest pins are placed first, at their bases (SPH-BLD-012). The other
//! blocks are placed in descending size order, each at the first aligned address that overlaps no
//! placed block. Under the PMSAv7 rules, every region is a power of two of at least 32 bytes on a
//! base aligned to its size. Under the PMSAv8 rules, every region is a multiple of 32 bytes on a
//! base that is a multiple of 32.
//!
//! Code goes into the task code area. The data of a task, and each buffer of a task, go into the task
//! data area of the core of the task. A cell or ring that tasks of more than one core use goes into
//! the shared area, and each other cell or ring into the task data area of the core of its tasks
//! (SPH-MC-043).

use crate::manifest::{Manifest, Rules, Task};
use hs_sophron_table::{
    REGION_DEVICE, REGION_EXECUTE, REGION_READ, REGION_SECRET, REGION_SHARED, REGION_WRITE,
};

/// The smallest region size, and the granule of PMSAv8.
const MIN_REGION: u32 = 32;

/// One region of a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    /// What the region covers, for the linker script and the report.
    pub label: String,
    /// The base address.
    pub base: u32,
    /// The size in bytes.
    pub size: u32,
    /// The attribute bits of the image table.
    pub attributes: u32,
}

/// The regions of every task, in task order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The regions of each task index.
    pub tasks: Vec<Vec<Region>>,
}

/// The memory area that a block goes into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// The task code area.
    Code,
    /// The task data area of a core.
    Data(u8),
    /// The area of the memory that tasks of more than one core use.
    Shared,
}

/// One block of memory to place.
struct Block {
    label: String,
    size: u32,
    alignment: u32,
    place: Place,
    pinned: Option<u32>,
}

/// The size and the alignment of a region for an object of `bytes`. PMSAv7 and NAPOT: the next power
/// of two, at least 32, aligned to itself. PMSAv8: the next multiple of 32, aligned to 32.
fn region_shape(bytes: u32, rules: Rules) -> (u32, u32) {
    let at_least = bytes.max(MIN_REGION);
    if rules == Rules::Pmsav8 {
        let size = at_least.checked_next_multiple_of(MIN_REGION).unwrap_or(0);
        return (size, MIN_REGION);
    }
    let size = at_least.checked_next_power_of_two().unwrap_or(0);
    (size, size)
}

/// The label of the status block of the system monitor (SPH-DBG-061).
pub const MONITOR_STATUS: &str = "monitor.status";

/// A placed block: label, base and size.
type Placed = (String, u32, u32);

/// Allocates the region plan.
///
/// # Errors
///
/// Gives a message when a task needs more regions than the limit, or memory runs out.
pub fn plan(manifest: &Manifest) -> Result<Plan, Vec<String>> {
    let mut errors = Vec::new();
    let placed = place_blocks(manifest, &mut errors);
    let mut plan = Plan { tasks: Vec::new() };
    for task in &manifest.tasks {
        let limit = usize::from(manifest.target.region_limit_of(task.core));
        let regions = task_regions(manifest, task, &placed);
        let over = limit > 0 && regions.len() > limit;
        if over {
            errors.push(format!(
                "task `{}` needs {} regions; the target has {limit}",
                task.name,
                regions.len()
            ));
        }
        plan.tasks.push(regions);
    }
    if errors.is_empty() {
        return Ok(plan);
    }
    Err(errors)
}

/// Gives the memory blocks of the manifest, largest first.
fn blocks_of(manifest: &Manifest) -> Vec<Block> {
    let mut blocks = Vec::new();
    for task in &manifest.tasks {
        let rules = manifest.target.rules_of(task.core);
        let (size, alignment) = region_shape(task.code_bytes, rules);
        blocks.push(Block {
            label: format!("{}.code", task.name),
            size,
            alignment,
            place: Place::Code,
            pinned: task.code_base,
        });
        let (size, alignment) =
            region_shape(task.stack_bytes.saturating_add(task.data_bytes), rules);
        blocks.push(Block {
            label: format!("{}.data", task.name),
            size,
            alignment,
            place: Place::Data(task.core),
            pinned: task.data_base,
        });
    }
    for cell in &manifest.cells {
        let (size, alignment) =
            region_shape(Manifest::cell_bytes(cell), cell_rules(manifest, cell));
        blocks.push(Block {
            label: format!("cell.{}", cell.name),
            size,
            alignment,
            place: cell_place(manifest, cell),
            pinned: cell.base,
        });
    }
    if manifest.monitor.is_some() {
        let (size, alignment) =
            region_shape(Manifest::MONITOR_STATUS_BYTES, manifest.target.rules_of(0));
        blocks.push(Block {
            label: String::from(MONITOR_STATUS),
            size,
            alignment,
            place: Place::Data(0),
            pinned: None,
        });
    }
    push_buffer_blocks(manifest, &mut blocks);
    // The largest block goes first, and the label orders blocks of one size, so that the plan
    // does not depend on the manifest order. The key reverses the size order.
    blocks.sort_by_key(block_order);
    blocks
}

/// Pushes a block for each DMA buffer and each block buffer of the manifest.
fn push_buffer_blocks(manifest: &Manifest, blocks: &mut Vec<Block>) {
    let mut buffers = Vec::new();
    for buffer in &manifest.dma_buffers {
        let core = manifest.core_of(&buffer.owner).unwrap_or(0);
        buffers.push((format!("dma.{}", buffer.name), buffer.bytes, core));
    }
    for buffer in &manifest.block_buffers {
        let core = manifest.core_of(&buffer.client).unwrap_or(0);
        buffers.push((format!("block.{}", buffer.name), buffer.bytes(), core));
    }
    for (label, bytes, core) in buffers {
        let (size, alignment) = region_shape(bytes, manifest.target.rules_of(core));
        blocks.push(Block {
            label,
            size,
            alignment,
            place: Place::Data(core),
            pinned: None,
        });
    }
}

/// Gives the region rules of a cell: the strictest rules of the cores of its tasks, so that each of
/// them can hold its region. A power-of-two shape on its own alignment obeys the PMSAv8 rules too.
fn cell_rules(manifest: &Manifest, cell: &crate::manifest::Cell) -> Rules {
    let mut rules = Rules::Pmsav8;
    for core in manifest.cell_cores(cell) {
        let core_rules = manifest.target.rules_of(core);
        if core_rules != Rules::Pmsav8 {
            rules = core_rules;
        }
    }
    rules
}

/// Gives the area of a cell: the shared area when tasks of more than one core use it, else the task
/// data area of the core of its tasks (SPH-MC-043).
fn cell_place(manifest: &Manifest, cell: &crate::manifest::Cell) -> Place {
    let cores = manifest.cell_cores(cell);
    if cores.len() > 1 {
        return Place::Shared;
    }
    let Some(core) = cores.first() else {
        return Place::Data(0);
    };
    Place::Data(*core)
}

fn block_order(block: &Block) -> (std::cmp::Reverse<u32>, String) {
    (std::cmp::Reverse(block.size), block.label.clone())
}

/// Places the pinned blocks at their bases, then each other block at the first free address
/// aligned to its size, in flash or in RAM.
fn place_blocks(manifest: &Manifest, errors: &mut Vec<String>) -> Vec<Placed> {
    let blocks = blocks_of(manifest);
    let mut placed = Vec::new();
    let mut areas = Vec::new();
    for block in &blocks {
        let Some(base) = block.pinned else {
            continue;
        };
        let area = area_of(manifest, block.place);
        let error = pin_error(block, base, area, &areas);
        if let Some(error) = error {
            errors.push(error);
            continue;
        }
        areas.push((block.label.clone(), base, block.size));
        placed.push((block.label.clone(), base, block.size));
    }
    for block in &blocks {
        if block.pinned.is_some() {
            continue;
        }
        let area = area_of(manifest, block.place);
        let Some(base) = first_free(area, block.size, block.alignment, &areas) else {
            errors.push(format!(
                "{} ({} bytes) does not fit in memory",
                block.label, block.size
            ));
            continue;
        };
        areas.push((block.label.clone(), base, block.size));
        placed.push((block.label.clone(), base, block.size));
    }
    placed
}

/// The base and the end of a memory area. An area that the family does not have is empty.
type Area = (u32, u64);

fn area_of(manifest: &Manifest, place: Place) -> Area {
    let target = &manifest.target;
    let (base, size) = if let Place::Data(core) = place {
        target.data_of(core).unwrap_or((0, 0))
    } else if place == Place::Shared {
        target.shared_data.unwrap_or((0, 0))
    } else {
        (target.flash_base, target.flash_size)
    };
    (base, u64::from(base) + u64::from(size))
}

/// Gives the defect of a pinned base, or `None` when the block can be placed there.
fn pin_error(block: &Block, base: u32, area: Area, placed: &[Placed]) -> Option<String> {
    let aligned = base.checked_rem(block.alignment) == Some(0);
    if !aligned {
        return Some(format!(
            "{} is pinned at 0x{base:08x}, which is not a multiple of its alignment {}",
            block.label, block.alignment
        ));
    }
    let inside = base >= area.0 && u64::from(base) + u64::from(block.size) <= area.1;
    if !inside {
        return Some(format!(
            "{} is pinned at 0x{base:08x}, outside the task memory",
            block.label
        ));
    }
    let Some(other) = overlapping(base, block.size, placed) else {
        return None;
    };
    Some(format!("{} at 0x{base:08x} overlaps {other}", block.label))
}

/// Gives the label of a placed block that overlaps the range, or `None`.
fn overlapping(base: u32, size: u32, placed: &[Placed]) -> Option<String> {
    let end = u64::from(base) + u64::from(size);
    for (label, other_base, other_size) in placed {
        let other_end = u64::from(*other_base) + u64::from(*other_size);
        let disjoint = end <= u64::from(*other_base) || other_end <= u64::from(base);
        if !disjoint {
            return Some(label.clone());
        }
    }
    None
}

/// Gives the first base in the area, aligned to `alignment`, where a block of `size` overlaps no
/// placed block.
fn first_free(area: Area, size: u32, alignment: u32, placed: &[Placed]) -> Option<u32> {
    let mut candidate = u64::from(align_up(area.0, alignment));
    // HA-ALLOW(HA-BOUNDED-LOOP): each iteration moves past one placed block or ends; there are
    // fewer placed blocks than iterations that move.
    while candidate + u64::from(size) <= area.1 {
        let Ok(base) = u32::try_from(candidate) else {
            return None;
        };
        let Some(other_end) = blocking(base, size, placed) else {
            return Some(base);
        };
        candidate = align_up_wide(other_end, alignment);
    }
    None
}

/// Gives the end address of a placed block that overlaps the range, or `None`. The end can be the
/// top of the address space, so it is a 64-bit value.
fn blocking(base: u32, size: u32, placed: &[Placed]) -> Option<u64> {
    let end = u64::from(base) + u64::from(size);
    for (_, other_base, other_size) in placed {
        let other_end = u64::from(*other_base) + u64::from(*other_size);
        let disjoint = end <= u64::from(*other_base) || other_end <= u64::from(base);
        if !disjoint {
            return Some(other_end);
        }
    }
    None
}

fn align_up_wide(value: u64, alignment: u32) -> u64 {
    let mask = u64::from(alignment.saturating_sub(1));
    value.saturating_add(mask) & !mask
}

fn align_up(value: u32, alignment: u32) -> u32 {
    let mask = alignment.saturating_sub(1);
    value.saturating_add(mask) & !mask
}

fn find(placed: &[Placed], label: &str) -> Option<(u32, u32)> {
    for (name, base, size) in placed {
        if name == label {
            return Some((*base, *size));
        }
    }
    None
}

fn push_region(regions: &mut Vec<Region>, placed: &[Placed], label: String, attributes: u32) {
    let Some((base, size)) = find(placed, &label) else {
        return;
    };
    regions.push(Region {
        label,
        base,
        size,
        attributes,
    });
}

fn task_regions(manifest: &Manifest, task: &Task, placed: &[Placed]) -> Vec<Region> {
    let mut regions = Vec::new();
    push_region(
        &mut regions,
        placed,
        format!("{}.code", task.name),
        REGION_READ | REGION_EXECUTE,
    );
    // The safe state sets a secret data region to zero (SPH-PORT-100).
    let secret = if task.secret { REGION_SECRET } else { 0 };
    push_region(
        &mut regions,
        placed,
        format!("{}.data", task.name),
        REGION_READ | REGION_WRITE | secret,
    );
    for cell in &manifest.cells {
        let label = format!("cell.{}", cell.name);
        if cell.writer == task.name {
            push_region(&mut regions, placed, label, REGION_READ | REGION_WRITE);
            continue;
        }
        let reads = cell.readers.contains(&task.name);
        if reads {
            push_region(&mut regions, placed, label, REGION_READ);
        }
    }
    for buffer in &manifest.dma_buffers {
        if buffer.owner == task.name {
            // Shared with a bus master: not cached, and no request or reply (SPH-BLD-018).
            push_region(
                &mut regions,
                placed,
                format!("dma.{}", buffer.name),
                REGION_READ | REGION_WRITE | REGION_SHARED,
            );
        }
    }
    for buffer in &manifest.block_buffers {
        let shares = buffer.client == task.name || buffer.driver == task.name;
        if shares {
            // Shared between a client and its block driver task, and with the bus master of the
            // device when the device has one: not cached (SPH-BLD-030).
            push_region(
                &mut regions,
                placed,
                format!("block.{}", buffer.name),
                REGION_READ | REGION_WRITE | REGION_SHARED,
            );
        }
    }
    if manifest.monitor.as_ref() == Some(&task.name) {
        // The kernel writes the block; the monitor task only reads it (SPH-DBG-061).
        push_region(
            &mut regions,
            placed,
            String::from(MONITOR_STATUS),
            REGION_READ,
        );
    }
    push_peripheral_regions(manifest, task, &mut regions);
    regions
}

/// Pushes a region for each peripheral of a task, and a read-only region of the port of its card
/// detect switch: the owner reads the switch, and cannot change the port (SPH-BLD-025).
fn push_peripheral_regions(manifest: &Manifest, task: &Task, regions: &mut Vec<Region>) {
    for peripheral in &manifest.peripherals {
        if peripheral.owner != task.name {
            continue;
        }
        // The owner of a peripheral in a read-only area reads it and does not write it (SPH-BLD-059).
        let write = if peripheral.read_only {
            0
        } else {
            REGION_WRITE
        };
        regions.push(Region {
            label: format!("peripheral.{}", peripheral.name),
            base: peripheral.base,
            size: peripheral.size,
            attributes: REGION_READ | write | REGION_DEVICE,
        });
        if let Some(detect) = &peripheral.card_detect {
            regions.push(Region {
                label: format!("card_detect.{}", peripheral.name),
                base: detect.base,
                size: detect.size,
                attributes: REGION_READ | REGION_DEVICE,
            });
        }
    }
}
