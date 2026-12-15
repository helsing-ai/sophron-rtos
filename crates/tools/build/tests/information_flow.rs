// @relation(SPH-STK-050, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests that each path between two tasks of a demonstration system on a target with a memory
//! protection unit is a channel that the manifest declares for the two tasks: a cell or a ring, a
//! block buffer, a request, a notification or an interrupt. The tests read the region plan and the
//! image table that the build tool gives for each manifest.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_build::{Manifest, Region, generate, plan};
use hs_sophron_table::Table;
use std::path::{Path, PathBuf};

/// The demonstration systems of the targets with a memory protection unit.
const SYSTEMS: [&str; 11] = [
    "demos/qemu",
    "demos/qemu-v8",
    "demos/qemu-perf",
    "demos/qemu-perf-v8",
    "demos/model-task",
    "demos/nucleo-h753zi",
    "demos/nucleo-h753zi-can",
    "demos/rp2350",
    "demos/rp2350-compound",
    "demos/rp2350-hybrid",
    "demos/s32k3",
];

fn manifest_of(system: &str) -> Manifest {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(system)
        .join("manifest.toml");
    Manifest::load(&path).unwrap_or_else(|errors| {
        panic!(
            "{system}: {:?}",
            errors.iter().map(ToString::to_string).collect::<Vec<_>>()
        )
    })
}

fn overlaps(first: &Region, second: &Region) -> bool {
    let (first_start, second_start) = (u64::from(first.base), u64::from(second.base));
    first_start < second_start + u64::from(second.size)
        && second_start < first_start + u64::from(first.size)
}

/// Tells whether the manifest declares a region of `label` as a channel between tasks `first` and
/// `second`: a cell or a ring that one writes and the other reads, or that both read, or a block
/// buffer that one serves to the other.
fn declares_shared(manifest: &Manifest, label: &str, first: &str, second: &str) -> bool {
    if let Some(name) = label.strip_prefix("cell.") {
        let Some(cell) = manifest.cells.iter().find(|cell| cell.name == name) else {
            return false;
        };
        let uses = |task: &str| cell.writer == task || cell.readers.iter().any(|r| r == task);
        let one_reads = cell.readers.iter().any(|r| r == first || r == second);
        return uses(first) && uses(second) && one_reads;
    }
    if let Some(name) = label.strip_prefix("block.") {
        let Some(buffer) = manifest.block_buffers.iter().find(|b| b.name == name) else {
            return false;
        };
        let pair = (buffer.client.as_str(), buffer.driver.as_str());
        return pair == (first, second) || pair == (second, first);
    }
    false
}

/// Checks each pair of regions of two tasks of a system, and gives the number that overlap.
fn check_pair(system: &str, manifest: &Manifest, pair: [(&str, &[Region]); 2]) -> usize {
    let [(first, first_regions), (second, second_regions)] = pair;
    let mut shared = 0;
    for first_region in first_regions {
        for second_region in second_regions.iter().filter(|r| overlaps(first_region, r)) {
            assert_eq!(
                first_region.label, second_region.label,
                "{system}: `{first}` and `{second}` share memory through two objects"
            );
            assert!(
                declares_shared(manifest, &first_region.label, first, second),
                "{system}: `{first}` and `{second}` share `{}`, which the manifest does not \
                 declare for the two",
                first_region.label
            );
            shared += 1;
        }
    }
    shared
}

/// @relation(SPH-STK-050, scope=function, role=Verifies)
#[test]
fn two_tasks_share_memory_only_through_a_declared_cell_ring_or_block_buffer() {
    let mut shared = 0_usize;
    for system in SYSTEMS {
        let manifest = manifest_of(system);
        let planned = plan(&manifest).expect("the plan fits");
        let tasks: Vec<(&str, &[Region])> = manifest
            .tasks
            .iter()
            .zip(&planned.tasks)
            .map(|(task, regions)| (task.name.as_str(), regions.as_slice()))
            .collect();
        for (index, first) in tasks.iter().enumerate() {
            for second in &tasks[index + 1..] {
                shared += check_pair(system, &manifest, [*first, *second]);
            }
        }
    }
    assert!(
        shared > 0,
        "the systems hold shared cells and block buffers"
    );
}

/// Gives the table bytes of each core of a system, with the manifest view of that core.
fn tables_of(manifest: &Manifest) -> Vec<(Manifest, Vec<u8>)> {
    let outputs = generate(manifest).expect("outputs");
    let mut tables = vec![(manifest.for_core(0), outputs.table)];
    for core in outputs.cores {
        tables.push((manifest.for_core(core.core), core.table));
    }
    tables
}

/// Checks that the send and the post permissions of task `index` of a core are the tasks that the
/// manifest names in its `sends_to` and `posts_to`.
fn check_permissions(system: &str, view: &Manifest, table: &Table<'_>, index: usize) {
    let task = &view.tasks[index];
    let entry = table
        .task(u8::try_from(index).unwrap())
        .expect("the task entry");
    assert_eq!(
        &entry.name[..task.name.len()],
        task.name.as_bytes(),
        "{system}: task order"
    );
    for (other_index, other) in view.tasks.iter().enumerate() {
        let bit = 1 << other_index;
        assert_eq!(
            entry.send_mask & bit != 0,
            task.sends_to.contains(&other.name),
            "{system}: the send permission of `{}` to `{}`",
            task.name,
            other.name
        );
        assert_eq!(
            entry.post_mask & bit != 0,
            task.posts_to.contains(&other.name),
            "{system}: the post permission of `{}` to `{}`",
            task.name,
            other.name
        );
    }
}

/// @relation(SPH-STK-050, scope=function, role=Verifies)
#[test]
fn a_task_sends_and_posts_only_to_the_tasks_that_the_manifest_names() {
    for system in SYSTEMS {
        let manifest = manifest_of(system);
        for (view, bytes) in tables_of(&manifest) {
            let table = Table::parse(&bytes).expect("the table");
            assert_eq!(usize::from(table.header().task_count), view.tasks.len());
            for index in 0..view.tasks.len() {
                check_permissions(system, &view, &table, index);
            }
        }
    }
}

/// @relation(SPH-STK-050, scope=function, role=Verifies)
#[test]
fn an_interrupt_reaches_only_the_task_that_the_manifest_gives_it_to() {
    for system in SYSTEMS {
        let manifest = manifest_of(system);
        for (view, bytes) in tables_of(&manifest) {
            let table = Table::parse(&bytes).expect("the table");
            assert_eq!(usize::from(table.header().irq_count), view.irqs.len());
            for (index, irq) in view.irqs.iter().enumerate() {
                let entry = table
                    .irq(u8::try_from(index).unwrap())
                    .expect("the interrupt entry");
                let owner = &view.tasks[usize::from(entry.owner)].name;
                assert_eq!(entry.irq, irq.irq, "{system}: interrupt order");
                assert_eq!(
                    owner, &irq.owner,
                    "{system}: the owner of interrupt {}",
                    irq.irq
                );
            }
        }
    }
}
