// @relation(SPH-MC-002, SPH-MC-003, SPH-MC-004, SPH-MC-010, SPH-MC-011, SPH-MC-043, SPH-BLD-002, SPH-BLD-028, SPH-BLD-023, SPH-BLD-024, SPH-BLD-025, SPH-PORT-020, SPH-PORT-021, SPH-PORT-023, SPH-PORT-025, SPH-PORT-045, SPH-DBG-061, SPH-BLD-035, SPH-BLD-043, SPH-BLD-042, SPH-BLD-048, SPH-STK-052, SPH-STK-053, SPH-BLD-052, SPH-BLD-056, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Manifest validation (SPH-BLD-002), and the validation of the family and boards that the manifest
//! names (SPH-PORT-020, SPH-PORT-021). Every check is a function of the parsed values only.

use crate::board::{Area, Board, Catalogue, Family};
use crate::manifest::{Band, FAULT_REPORT, Manifest, SELF_TEST, TASK_STATE, Task};
use hs_sophron_task::{MAX_INTERRUPTS, MAX_TASKS};
use std::collections::BTreeSet;
use std::fmt;

/// A defect of the manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    /// The text is not a valid manifest, or holds an unknown field.
    Syntax(String),
    /// A rule of SPH-KRN-004 or SPH-BLD-002 is false.
    Rule(String),
}

impl fmt::Display for ManifestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let ManifestError::Syntax(message) = self {
            return write!(formatter, "manifest syntax: {message}");
        }
        if let ManifestError::Rule(message) = self {
            return write!(formatter, "manifest rule: {message}");
        }
        Ok(())
    }
}

/// Collects defects.
struct Errors(Vec<ManifestError>);

impl Errors {
    fn rule(&mut self, message: String) {
        self.0.push(ManifestError::Rule(message));
    }
}

/// Gives every defect of the manifest.
pub fn validate(manifest: &Manifest, catalogue: &Catalogue) -> Vec<ManifestError> {
    let mut errors = Errors(Vec::new());
    check_family(&catalogue.family, &mut errors);
    check_boards(catalogue, &mut errors);
    check_counts(manifest, &mut errors);
    check_names(manifest, &mut errors);
    check_tasks(manifest, &mut errors);
    check_permissions(manifest, &mut errors);
    check_cells(manifest, &mut errors);
    check_irqs(manifest, &mut errors);
    check_polling(manifest, &mut errors);
    check_peripherals(manifest, &mut errors);
    check_timer_bits(manifest, &mut errors);
    check_dma_buffers(manifest, &mut errors);
    check_engine_owners(manifest, &mut errors);
    check_dma_domains(manifest, &catalogue.family, &mut errors);
    check_block_clients(manifest, &mut errors);
    check_image_identity(manifest, &mut errors);
    check_network(manifest, &mut errors);
    check_block_buffers(manifest, &mut errors);
    check_unclaimed_masters(manifest, &mut errors);
    check_monitor(manifest, &mut errors);
    check_watch(manifest, &mut errors);
    for message in crate::health::check(manifest) {
        errors.rule(message);
    }
    check_cores(manifest, &mut errors);
    errors.0
}

/// No unclaimed task owns a DMA buffer, shares a block buffer, or owns a peripheral that holds a bus
/// master (SPH-BLD-048).
fn check_unclaimed_masters(manifest: &Manifest, errors: &mut Errors) {
    for buffer in &manifest.dma_buffers {
        if is_unclaimed(manifest, &buffer.owner) {
            errors.rule(format!(
                "unclaimed task `{}` owns DMA buffer `{}`",
                buffer.owner, buffer.name
            ));
        }
    }
    for buffer in &manifest.block_buffers {
        for name in [&buffer.client, &buffer.driver] {
            if is_unclaimed(manifest, name) {
                errors.rule(format!(
                    "unclaimed task `{name}` shares block buffer `{}`",
                    buffer.name
                ));
            }
        }
    }
    for peripheral in &manifest.peripherals {
        if peripheral.bus_master.is_some() && is_unclaimed(manifest, &peripheral.owner) {
            errors.rule(format!(
                "unclaimed task `{}` owns `{}`, which holds a bus master",
                peripheral.owner, peripheral.name
            ));
        }
    }
}

/// Tells whether the task `name` is an unclaimed task of the manifest.
fn is_unclaimed(manifest: &Manifest, name: &str) -> bool {
    let Some(task) = manifest.task(name) else {
        return false;
    };
    task.band == Band::Unclaimed
}

/// The rules of a system of more than one core (SPH-MC-002, SPH-MC-003, SPH-MC-004, SPH-MC-010,
/// SPH-MC-011): each task runs on a core of the family; each other core has its supervisor on it, in
/// the safety band of its instance; no send and no post crosses cores; a task on another core owns
/// only a doorbell and the doorbell interrupt; a safety task of core 0 reads no cell that a task of
/// another core writes; and a cell of two cores has the shared area.
fn check_cores(manifest: &Manifest, errors: &mut Errors) {
    let count = manifest.target.core_count();
    for task in &manifest.tasks {
        if usize::from(task.core) >= count {
            errors.rule(format!(
                "task `{}` runs on core {}, which the family does not have",
                task.name, task.core
            ));
        }
    }
    check_core_entries(manifest, errors);
    check_cross_core_permissions(manifest, errors);
    check_other_core_hardware(manifest, errors);
    check_cross_core_cells(manifest, errors);
    let other_core = manifest
        .monitor
        .iter()
        .chain(manifest.watchdog.iter())
        .chain(manifest.health.iter());
    for name in other_core {
        if manifest.core_of(name).unwrap_or(0) != 0 {
            errors.rule(format!(
                "task `{name}` serves core 0 and runs on another core"
            ));
        }
    }
}

/// Each core other than core 0 that runs a task has one core entry, whose supervisor is a safety task
/// of that core (SPH-MC-004).
fn check_core_entries(manifest: &Manifest, errors: &mut Errors) {
    let mut seen = BTreeSet::new();
    for entry in &manifest.cores {
        if entry.index == 0 || !seen.insert(entry.index) {
            errors.rule(format!(
                "core entry {} is core 0 or is given two times",
                entry.index
            ));
        }
        let Some(supervisor) = manifest.task(&entry.supervisor) else {
            errors.rule(format!(
                "the supervisor `{}` of core {} is not a task",
                entry.supervisor, entry.index
            ));
            continue;
        };
        let on_core = supervisor.core == entry.index && supervisor.band == Band::Safety;
        if !on_core {
            errors.rule(format!(
                "the supervisor `{}` of core {} is not a safety task of that core",
                entry.supervisor, entry.index
            ));
        }
    }
    for task in &manifest.tasks {
        let named = task.core == 0 || seen.contains(&task.core);
        if !named {
            errors.rule(format!(
                "task `{}` runs on core {}, which has no core entry with its supervisor",
                task.name, task.core
            ));
        }
    }
    if manifest.core_of(&manifest.supervisor).unwrap_or(0) != 0 {
        errors.rule(format!(
            "the supervisor `{}` of core 0 runs on another core",
            manifest.supervisor
        ));
    }
}

/// No send and no post crosses cores (SPH-MC-010, SPH-MC-011).
fn check_cross_core_permissions(manifest: &Manifest, errors: &mut Errors) {
    for task in &manifest.tasks {
        let targets = task.sends_to.iter().chain(task.posts_to.iter());
        for target in targets {
            let Some(core) = manifest.core_of(target) else {
                continue;
            };
            if core != task.core {
                errors.rule(format!(
                    "task `{}` of core {} sends or posts to `{target}` of core {core}; use a doorbell",
                    task.name, task.core
                ));
            }
        }
    }
}

/// A task of a core other than core 0 owns only a doorbell that rings another core, and only the
/// doorbell interrupt (SPH-MC-003, SPH-MC-011). A doorbell rings a core whose doorbell interrupt has
/// an owner.
fn check_other_core_hardware(manifest: &Manifest, errors: &mut Errors) {
    for peripheral in &manifest.peripherals {
        let core = manifest.core_of(&peripheral.owner).unwrap_or(0);
        let Some(rings) = peripheral.rings_core else {
            if core != 0 {
                errors.rule(format!(
                    "task `{}` of core {core} owns peripheral `{}`; only core 0 owns hardware",
                    peripheral.owner, peripheral.name
                ));
            }
            continue;
        };
        if rings == core {
            errors.rule(format!(
                "doorbell `{}` rings core {rings}, the core of its owner `{}`",
                peripheral.name, peripheral.owner
            ));
        }
        let mut answered = false;
        for irq in &manifest.irqs {
            let receiver = manifest.core_of(&irq.owner) == Some(rings);
            answered |= receiver && is_doorbell(manifest, irq.irq);
        }
        if !answered {
            errors.rule(format!(
                "doorbell `{}` rings core {rings}, where no task owns the doorbell interrupt",
                peripheral.name
            ));
        }
    }
    for irq in &manifest.irqs {
        let core = manifest.core_of(&irq.owner).unwrap_or(0);
        if core != 0 && !is_doorbell(manifest, irq.irq) {
            errors.rule(format!(
                "task `{}` of core {core} owns interrupt {}; only core 0 owns hardware",
                irq.owner, irq.irq
            ));
        }
    }
}

/// Tells whether interrupt `irq` is the doorbell interrupt, or a source of the line of the doorbell
/// interrupt (SPH-MC-011, SPH-PORT-066).
fn is_doorbell(manifest: &Manifest, irq: u8) -> bool {
    let Some(doorbell) = manifest.doorbell_irq else {
        return false;
    };
    if irq == doorbell {
        return true;
    }
    let Some(source) = manifest.interrupt_source(irq) else {
        return false;
    };
    source.line == doorbell
}

/// A safety task of core 0 reads no cell that a task of another core writes, and a cell of two cores
/// has the shared area of the family (SPH-MC-004, SPH-MC-012, SPH-MC-043).
fn check_cross_core_cells(manifest: &Manifest, errors: &mut Errors) {
    for cell in &manifest.cells {
        if manifest.cell_cores(cell).len() > 1 && manifest.target.shared_data.is_none() {
            errors.rule(format!(
                "cell `{}` is used on more than one core, and the family has no shared area",
                cell.name
            ));
        }
        let writer_core = manifest.core_of(&cell.writer).unwrap_or(0);
        for reader in &cell.readers {
            let Some(task) = manifest.task(reader) else {
                continue;
            };
            let crosses = task.core != writer_core && writer_core != 0;
            if crosses && task.band == Band::Safety {
                errors.rule(format!(
                    "safety task `{reader}` reads cell `{}`, which a task of core {writer_core} writes",
                    cell.name
                ));
            }
        }
    }
}

/// The monitor task is a QM task of the manifest on a target with a memory protection unit, so
/// that a read-only region confines it to the status block (SPH-DBG-061).
fn check_monitor(manifest: &Manifest, errors: &mut Errors) {
    let Some(name) = &manifest.monitor else {
        return;
    };
    let Some(task) = manifest.task(name) else {
        errors.rule(format!("the monitor task `{name}` is not a task"));
        return;
    };
    if let crate::manifest::Band::Safety = task.band {
        errors.rule(format!("the monitor task `{name}` is a safety task"));
    }
    if manifest.target.host {
        errors.rule(String::from(
            "the host port has no memory protection unit for a monitor task",
        ));
    }
}

/// The watch windows and the watchdog task obey SPH-BLD-024.
fn check_watch(manifest: &Manifest, errors: &mut Errors) {
    let mut watched = Vec::new();
    for task in &manifest.tasks {
        let (Some(min), Some(max)) = (task.watch_min_ds, task.watch_max_ds) else {
            check_half_window(task, errors);
            continue;
        };
        if min >= max {
            errors.rule(format!(
                "task `{}` has a watch window whose minimum is not less than its maximum",
                task.name
            ));
        }
        watched.push(task);
    }
    let Some(name) = &manifest.watchdog else {
        if !watched.is_empty() {
            errors.rule(String::from(
                "the manifest gives watch windows and names no watchdog task",
            ));
        }
        return;
    };
    let Some(watchdog) = manifest.task(name) else {
        errors.rule(format!("the watchdog task `{name}` is not a task"));
        return;
    };
    check_watchdog_task(manifest, watchdog, &watched, errors);
}

/// A task gives both values of a watch window or neither.
fn check_half_window(task: &Task, errors: &mut Errors) {
    if task.watch_min_ds.is_some() {
        errors.rule(format!(
            "task `{}` gives `watch_min_ds` without `watch_max_ds`",
            task.name
        ));
    }
    if task.watch_max_ds.is_some() {
        errors.rule(format!(
            "task `{}` gives `watch_max_ds` without `watch_min_ds`",
            task.name
        ));
    }
}

/// Each watched task can check in with the watchdog task, and the watchdog task has both grants.
fn check_watchdog_task(
    manifest: &Manifest,
    watchdog: &Task,
    watched: &[&Task],
    errors: &mut Errors,
) {
    let both = hs_sophron_table::GRANT_FAULT_REPORT | hs_sophron_table::GRANT_TASK_STATE;
    if watchdog.grant_bits(false) & both != both {
        errors.rule(format!(
            "watchdog task `{}` does not have the fault report and the task state query",
            watchdog.name
        ));
    }
    for task in watched {
        let supervisor = task.name == manifest.supervisor;
        if supervisor && !task.posts_to.contains(&watchdog.name) {
            errors.rule(format!(
                "the supervisor may not post to watchdog task `{}`",
                watchdog.name
            ));
        }
        if !supervisor && !task.sends_to.contains(&watchdog.name) {
            errors.rule(format!(
                "watched task `{}` may not send to watchdog task `{}`",
                task.name, watchdog.name
            ));
        }
    }
    if manifest.check_in_bit().is_none() {
        errors.rule(format!(
            "watchdog task `{}` has no free notification bit for the check-in of the supervisor",
            watchdog.name
        ));
    }
}

/// The instruction sets, the floating-point ABIs and the region rules that the build tool knows.
const FAMILY_KINDS: [(&str, &str, &str); 7] = [
    ("thumbv7m", "soft", "pmsav7"),
    ("thumbv7em", "soft", "pmsav7"),
    ("thumbv7em", "hard", "pmsav7"),
    ("thumbv8m", "soft", "pmsav8"),
    ("thumbv8m", "hard", "pmsav8"),
    ("riscv32imac", "soft", "napot"),
    ("host", "native", "none"),
];

/// The instruction set, the floating-point ABI and the region rules of each core are a known kind, and
/// a core has task regions exactly when it has region rules (SPH-PORT-020, SPH-PORT-067).
fn check_core_arch(core: u8, arch: &crate::board::CoreArch, errors: &mut Errors) {
    let mut known = false;
    for (instruction_set, float_abi, rules) in FAMILY_KINDS {
        let matches = arch.instruction_set == instruction_set
            && arch.float_abi == float_abi
            && arch.region_rules == rules;
        known = known || matches;
    }
    if !known {
        errors.rule(format!(
            "core {core}: instruction set `{}` with floating-point ABI `{}` and region rules `{}` is not supported",
            arch.instruction_set, arch.float_abi, arch.region_rules
        ));
    }
    let has_mpu = arch.region_rules != "none";
    let regions_ok = has_mpu == (arch.task_regions > 0);
    if !regions_ok {
        errors.rule(format!(
            "core {core}: a core has task regions exactly when it has region rules"
        ));
    }
}

/// The architecture layers, with the instruction set and the floating-point ABI of a family that
/// each one agrees with (SPH-PORT-025).
const ARCHITECTURE_LAYERS: [(&str, &str, &str); 7] = [
    ("armv7m", "thumbv7m", "soft"),
    ("armv7m", "thumbv7em", "soft"),
    ("armv7m-hf", "thumbv7em", "hard"),
    ("armv8m", "thumbv8m", "soft"),
    ("armv8m-hf", "thumbv8m", "hard"),
    ("rv32", "riscv32imac", "soft"),
    ("host", "host", "native"),
];

/// The largest N of a restart policy (SPH-SUP-004).
const MAX_RESTART_TIMES: u8 = 8;
/// The largest finite T of a restart policy, in seconds: 24 hours (SPH-SUP-004).
const MAX_RESTART_WINDOW_S: u32 = 86_400;

/// The rules of SPH-BLD-002 for a task with no `restart_times`: it is a safety task, and it gives no
/// window.
fn check_no_restart(task: &Task, errors: &mut Errors) {
    let name = &task.name;
    if task.band != Band::Safety {
        errors.rule(format!(
            "{} task `{name}` declares no restart policy; give `restart_times = N` with `restart_within_s = T` or `restart_within = \"forever\"`, or `restart_times = 0`",
            task.band.label()
        ));
    }
    let window = task.restart_within.is_some() || task.restart_within_s.is_some();
    if window {
        errors.rule(format!(
            "task `{name}` gives a restart window without `restart_times`"
        ));
    }
}

/// The restart policy rules of SPH-BLD-002: a QM task and an unclaimed task declare one, a safety
/// task does not, N is 8 or fewer, a window is either finite and 1 to 86 400 seconds or
/// `"forever"`, and N of 0 has no window.
fn check_restart(task: &Task, errors: &mut Errors) {
    let name = &task.name;
    let window = task.restart_within.is_some() || task.restart_within_s.is_some();
    let Some(times) = task.restart_times else {
        check_no_restart(task, errors);
        return;
    };
    if task.band == Band::Safety {
        errors.rule(format!(
            "safety task `{name}` declares a restart policy; a safety fault stops the system"
        ));
        return;
    }
    if times > MAX_RESTART_TIMES {
        errors.rule(format!(
            "task `{name}` has `restart_times = {times}`; the largest is {MAX_RESTART_TIMES}"
        ));
    }
    let forever = task.restart_within.as_deref() == Some(crate::manifest::FOREVER);
    let unknown = task.restart_within.is_some() && !forever;
    if unknown {
        errors.rule(format!(
            "task `{name}` has a `restart_within` that is not \"forever\""
        ));
    }
    let both = task.restart_within.is_some() && task.restart_within_s.is_some();
    if both {
        errors.rule(format!(
            "task `{name}` gives both `restart_within` and `restart_within_s`"
        ));
    }
    if times == 0 {
        if window {
            errors.rule(format!(
                "task `{name}` gives a restart window with `restart_times = 0`; the window has no effect"
            ));
        }
        return;
    }
    if !window {
        errors.rule(format!(
            "task `{name}` gives no restart window; give `restart_within_s` or `restart_within = \"forever\"`"
        ));
    }
    let Some(seconds) = task.restart_within_s else {
        return;
    };
    if seconds == 0 || seconds > MAX_RESTART_WINDOW_S {
        errors.rule(format!(
            "task `{name}` has a restart window of {seconds} s; it shall be 1 to {MAX_RESTART_WINDOW_S} s"
        ));
    }
}

/// The period budget rules of SPH-KRN-054.
/// Each grant of a task is a known grant, stated one time (SPH-BLD-023).
fn check_grants(task: &Task, errors: &mut Errors) {
    let mut seen = BTreeSet::new();
    for grant in task.grants.iter().chain(task.debug_grants.iter()) {
        if task.band == Band::Unclaimed && grant == FAULT_REPORT {
            errors.rule(format!(
                "unclaimed task `{}` states the fault report; no build grants it to an unclaimed task",
                task.name
            ));
        }
        // The kernel refuses the grant to a task of a lower band (SPH-KRN-086), so the build refuses
        // it in both lists (SPH-BLD-052).
        if task.band != Band::Safety && grant == SELF_TEST {
            errors.rule(format!(
                "task `{}` states the self-test grant; only a safety task may have it",
                task.name
            ));
        }
        let known = grant == FAULT_REPORT || grant == TASK_STATE || grant == SELF_TEST;
        if !known {
            errors.rule(format!(
                "task `{}` states unknown grant `{grant}`",
                task.name
            ));
        }
        if !seen.insert(grant.as_str()) {
            errors.rule(format!(
                "task `{}` states grant `{grant}` two times",
                task.name
            ));
        }
    }
}

fn check_period(task: &Task, errors: &mut Errors) {
    let name = &task.name;
    if task.period_us == 0 {
        errors.rule(format!("task `{name}` has a period of zero"));
    }
    if task.period_budget_us == 0 {
        errors.rule(format!("task `{name}` has a period budget of zero"));
    }
    if task.period_budget_us > task.period_us {
        errors.rule(format!(
            "task `{name}` has a period budget greater than its period"
        ));
    }
    if task.budget_us > task.period_budget_us {
        errors.rule(format!(
            "task `{name}` has a budget greater than its period budget"
        ));
    }
}

fn check_family(family: &Family, errors: &mut Errors) {
    let mut cores = vec![0];
    for core in &family.cores {
        cores.push(core.index);
    }
    for core in cores {
        let Some(arch) = family.arch_of(core) else {
            continue;
        };
        check_core_arch(core, &arch, errors);
    }
    let disjoint = !overlaps(family.task_code, family.task_data);
    if !disjoint {
        errors.rule(String::from(
            "the task code and task data areas of the family overlap",
        ));
    }
    check_family_cores(family, errors);
    check_family_domains(family, errors);
}

/// Each group of bus masters that share one access domain holds two or more bus masters that the
/// family declares, and no bus master is in two groups (SPH-BLD-056).
fn check_family_domains(family: &Family, errors: &mut Errors) {
    let mut grouped = BTreeSet::new();
    for domain in &family.dma_domains {
        let members = domain.masters.join("`, `");
        if domain.masters.len() < 2 {
            errors.rule(format!(
                "the access domain of `{members}` holds fewer than two bus masters"
            ));
        }
        for master in &domain.masters {
            if !family.dma_masters.contains(master) {
                errors.rule(format!(
                    "the access domain of `{members}` names `{master}`, which is not in `dma_masters`"
                ));
            }
            if !grouped.insert(master) {
                errors.rule(format!("bus master `{master}` is in two access domains"));
            }
        }
    }
}

/// The areas of a family of more than one core: one entry for each core from 1, a shared area, and
/// no two areas that overlap (SPH-MC-043).
fn check_family_cores(family: &Family, errors: &mut Errors) {
    if family.cores.is_empty() {
        if family.shared_data.is_some() {
            errors.rule(String::from("a family of one core states a shared area"));
        }
        return;
    }
    let Some(shared) = family.shared_data else {
        errors.rule(String::from(
            "a family of more than one core states no shared area",
        ));
        return;
    };
    let mut areas = vec![family.task_code, family.task_data, shared];
    for (position, core) in family.cores.iter().enumerate() {
        let expected = position.saturating_add(1);
        if usize::from(core.index) != expected {
            errors.rule(format!(
                "the core entries of the family are not cores 1 to {} in order",
                family.cores.len()
            ));
        }
        areas.push(core.task_data());
    }
    for (first, second) in overlapping_pairs(&areas) {
        errors.rule(format!(
            "the family areas at 0x{:08x} and 0x{:08x} overlap",
            first.base, second.base
        ));
    }
}

fn check_boards(catalogue: &Catalogue, errors: &mut Errors) {
    if catalogue.boards.is_empty() {
        errors.rule(String::from("the manifest names no board"));
    }
    for (name, board) in &catalogue.boards {
        check_board(name, board, &catalogue.family, errors);
    }
    check_boards_agree_on_task_areas(catalogue, errors);
}

/// @relation(SPH-BLD-062, scope=function)
/// Each board of the manifest states each task memory area of the first board at the same base,
/// size and kinds, and states no other area, whether or not a task owns the area: one manifest
/// builds one region plan for all its boards (SPH-BLD-062).
fn check_boards_agree_on_task_areas(catalogue: &Catalogue, errors: &mut Errors) {
    let Some((_, first)) = catalogue.boards.first() else {
        return;
    };
    for (name, board) in catalogue.boards.iter().skip(1) {
        let mut names = BTreeSet::new();
        for area in first.task_areas.iter().chain(board.task_areas.iter()) {
            names.insert(area.name.as_str());
        }
        for area_name in names {
            let same = first.task_area(area_name) == board.task_area(area_name);
            if !same {
                errors.rule(format!(
                    "task memory area `{area_name}` differs on board `{name}`"
                ));
            }
        }
    }
}

/// Tells whether the architecture layer of a core of a board agrees with the instruction set and the
/// floating-point ABI of that core of its family (SPH-PORT-025, SPH-PORT-068).
fn layer_agrees(layer_name: &str, arch: &crate::board::CoreArch) -> bool {
    let mut agrees = false;
    for (layer, instruction_set, float_abi) in ARCHITECTURE_LAYERS {
        agrees = agrees
            || (layer_name == layer
                && arch.instruction_set == instruction_set
                && arch.float_abi == float_abi);
    }
    agrees
}

/// Each core of a board has an architecture layer that agrees with that core of its family.
fn check_board_layers(name: &str, board: &Board, family: &Family, errors: &mut Errors) {
    let mut cores = vec![0];
    for core in &family.cores {
        cores.push(core.index);
    }
    for core in cores {
        let Some(arch) = family.arch_of(core) else {
            continue;
        };
        let layer = board.architecture_of(core);
        if !layer_agrees(layer, &arch) {
            errors.rule(format!(
                "board `{name}`: architecture layer `{layer}` of core {core} does not agree with instruction set `{}` and floating-point ABI `{}`",
                arch.instruction_set, arch.float_abi
            ));
        }
    }
}

/// Each task area of the family is memory of the board, outside the kernel areas, the board has
/// the regions that the family gives a task, and its architecture layer agrees with the family
/// (SPH-PORT-021, SPH-PORT-023, SPH-PORT-025).
fn check_board(name: &str, board: &Board, family: &Family, errors: &mut Errors) {
    check_board_layers(name, board, family, errors);
    let kernel_areas = check_kernel_areas(name, board, family, errors);
    for area in family_areas(family) {
        if !in_memory(area, board) {
            errors.rule(format!(
                "board `{name}`: the family area at 0x{:08x} is not memory of the board",
                area.base
            ));
        }
        let mut clear = true;
        for kernel in &kernel_areas {
            clear &= !overlaps(area, *kernel);
        }
        if !clear {
            errors.rule(format!(
                "board `{name}`: the family area at 0x{:08x} overlaps a kernel area",
                area.base
            ));
        }
    }
    check_task_areas(name, board, family, &kernel_areas, errors);
    if board.mpu_regions < family.task_regions {
        errors.rule(format!(
            "board `{name}` has {} regions; the family gives a task {}",
            board.mpu_regions, family.task_regions
        ));
    }
}

/// @relation(SPH-BLD-062, SPH-PORT-111, scope=function)
/// Each task memory area of a board is memory of the board, and shares no byte with a kernel area
/// or a task area of the family (SPH-PORT-111, SPH-BLD-062).
fn check_task_areas(
    name: &str,
    board: &Board,
    family: &Family,
    kernel_areas: &[Area],
    errors: &mut Errors,
) {
    for task_area in &board.task_areas {
        let area = task_area.area();
        if !in_memory(area, board) {
            errors.rule(format!(
                "board `{name}`: task memory area `{}` is not memory of the board",
                task_area.name
            ));
        }
        let mut over_kernel = false;
        for kernel in kernel_areas {
            over_kernel |= overlaps(area, *kernel);
        }
        let mut over_family = false;
        for family_area in family_areas(family) {
            over_family |= overlaps(area, family_area);
        }
        if over_kernel {
            errors.rule(format!(
                "board `{name}`: task memory area `{}` shares a byte with a kernel area",
                task_area.name
            ));
        }
        if over_family {
            errors.rule(format!(
                "board `{name}`: task memory area `{}` shares a byte with a task area of the family",
                task_area.name
            ));
        }
    }
}

/// Gives each task area of a family: the code, the data of each core, and the shared area.
fn family_areas(family: &Family) -> Vec<Area> {
    let mut areas = vec![family.task_code, family.task_data];
    areas.extend(family.shared_data);
    for core in &family.cores {
        areas.push(core.task_data());
    }
    areas
}

/// The board declares the kernel areas of each core of the family, and no two of them overlap
/// (SPH-MC-043). Gives each kernel area.
fn check_kernel_areas(
    name: &str,
    board: &Board,
    family: &Family,
    errors: &mut Errors,
) -> Vec<Area> {
    let mut kernel_areas = vec![board.kernel_code, board.kernel_data];
    let mut declared = Vec::new();
    for core in &board.cores {
        kernel_areas.push(core.kernel_code());
        kernel_areas.push(core.kernel_data());
        declared.push(core.index);
    }
    let mut wanted = Vec::new();
    for core in &family.cores {
        wanted.push(core.index);
    }
    if declared != wanted {
        errors.rule(format!(
            "board `{name}` declares the kernel areas of cores {declared:?}; the family has cores {wanted:?} besides core 0"
        ));
    }
    for (first, second) in overlapping_pairs(&kernel_areas) {
        errors.rule(format!(
            "board `{name}`: the kernel areas at 0x{:08x} and 0x{:08x} overlap",
            first.base, second.base
        ));
    }
    kernel_areas
}

/// Gives each pair of areas of a list that overlap.
fn overlapping_pairs(areas: &[Area]) -> Vec<(Area, Area)> {
    let mut pairs = Vec::new();
    for (index, first) in areas.iter().enumerate() {
        for second in areas.iter().skip(index.saturating_add(1)) {
            if overlaps(*first, *second) {
                pairs.push((*first, *second));
            }
        }
    }
    pairs
}

fn end_of(area: Area) -> u64 {
    u64::from(area.base) + u64::from(area.size)
}

fn overlaps(first: Area, second: Area) -> bool {
    let empty = first.size == 0 || second.size == 0;
    let apart = end_of(first) <= u64::from(second.base) || end_of(second) <= u64::from(first.base);
    !(empty || apart)
}

fn in_memory(area: Area, board: &Board) -> bool {
    for memory in &board.memory {
        let inside = area.base >= memory.base
            && end_of(area) <= u64::from(memory.base) + u64::from(memory.size);
        if inside {
            return true;
        }
    }
    false
}

fn check_counts(manifest: &Manifest, errors: &mut Errors) {
    for core in 0..manifest.target.core_count() {
        let core = u8::try_from(core).unwrap_or(u8::MAX);
        let view = manifest.for_core(core);
        let tasks = view.tasks.len();
        let tasks_ok = (1..=MAX_TASKS).contains(&tasks);
        if !tasks_ok && (core == 0 || tasks > 0) {
            errors.rule(format!(
                "core {core} holds {tasks} tasks; 1 to {MAX_TASKS} are permitted by the task capacity (SPH-KRN-087)"
            ));
        }
        let irqs = view.irqs.len();
        if irqs > MAX_INTERRUPTS {
            errors.rule(format!(
                "core {core} holds {irqs} interrupts; {MAX_INTERRUPTS} or fewer are permitted by the interrupt capacity (SPH-KRN-087)"
            ));
        }
    }
    if manifest.fault_bit > 31 {
        errors.rule(format!(
            "fault_bit {} is not a bit of a u32",
            manifest.fault_bit
        ));
    }
}

fn check_names(manifest: &Manifest, errors: &mut Errors) {
    let mut names: Vec<(&str, &String)> = Vec::new();
    for task in &manifest.tasks {
        names.push(("task", &task.name));
    }
    for cell in &manifest.cells {
        names.push(("cell", &cell.name));
    }
    for peripheral in &manifest.peripherals {
        names.push(("peripheral", &peripheral.name));
    }
    for buffer in &manifest.dma_buffers {
        names.push(("DMA buffer", &buffer.name));
    }
    for buffer in &manifest.block_buffers {
        names.push(("block buffer", &buffer.name));
    }
    let mut seen = BTreeSet::new();
    for (kind, name) in names {
        let fresh = seen.insert(name.clone());
        if !fresh {
            errors.rule(format!("the name `{name}` ({kind}) is used two times"));
        }
        let valid = is_identifier(name);
        if !valid {
            errors.rule(format!(
                "the {kind} name `{name}` is not a Rust identifier of 1 to 16 bytes"
            ));
        }
    }
    check_output_names(manifest, &seen, errors);
    let supervisor = manifest.task(&manifest.supervisor);
    let Some(supervisor) = supervisor else {
        errors.rule(format!(
            "the supervisor `{}` is not a task",
            manifest.supervisor
        ));
        return;
    };
    if supervisor.band != Band::Safety {
        errors.rule(format!(
            "the supervisor `{}` is not a safety task",
            supervisor.name
        ));
    }
}

/// The fields of a peripherals struct that the build tool names itself (SPH-BLD-015, SPH-BLD-019,
/// SPH-DBG-061).
const RESERVED_FIELDS: [&str; 3] = ["grants", "dma_grants", "status"];

/// The name of each output pin is a field of the start code of its client, so it shall be a Rust
/// identifier, and no other name of the system or of a device, nor a field that the build tool names
/// (SPH-BLD-058). The build tool names the fields of a peripheral with the name of the peripheral and
/// an underscore, for example `spi1_irq`, so an output pin name shall not begin with that prefix.
fn check_output_names(manifest: &Manifest, seen: &BTreeSet<String>, errors: &mut Errors) {
    for output in &manifest.outputs {
        let name = &output.pin.name;
        if !is_identifier(name) {
            errors.rule(format!(
                "the output pin name `{name}` is not a Rust identifier of 1 to 16 bytes"
            ));
        }
        let mut taken = seen.contains(name) || RESERVED_FIELDS.contains(&name.as_str());
        for device in &manifest.devices.spi {
            taken = taken || &device.device.name == name;
        }
        for device in &manifest.devices.i2c {
            taken = taken || &device.device.name == name;
        }
        for peripheral in &manifest.peripherals {
            let prefix = format!("{}_", peripheral.name);
            taken = taken || name.starts_with(&prefix);
        }
        if taken {
            errors.rule(format!(
                "the output pin name `{name}` is the name of another field or item"
            ));
        }
    }
}

fn is_identifier(name: &str) -> bool {
    let length_ok = (1..=16).contains(&name.len());
    if !length_ok {
        return false;
    }
    for (position, character) in name.chars().enumerate() {
        let lower = character.is_ascii_lowercase();
        let underscore = character == '_';
        let digit = character.is_ascii_digit();
        let first = position == 0;
        let valid = lower || underscore || (digit && !first);
        if !valid {
            return false;
        }
    }
    true
}

fn check_tasks(manifest: &Manifest, errors: &mut Errors) {
    let mut positions = [0usize; 256];
    for task in &manifest.tasks {
        // The priority of a task is its position among the tasks of its core (SPH-MC-002).
        let slot = positions.get_mut(usize::from(task.core));
        let Some(slot) = slot else {
            continue;
        };
        let position = *slot;
        *slot = position.saturating_add(1);
        let in_order = usize::from(task.priority) == position;
        if !in_order {
            errors.rule(format!(
                "task `{}` has priority {}; the priority of a task is its position {position}",
                task.name, task.priority
            ));
        }
        if task.budget_us == 0 {
            errors.rule(format!("task `{}` has a budget of zero", task.name));
        }
        check_period(task, errors);
        check_restart(task, errors);
        check_grants(task, errors);
        if task.stack_bytes == 0 {
            errors.rule(format!("task `{}` has a stack of zero bytes", task.name));
        }
    }
    for higher in &manifest.tasks {
        for lower in &manifest.tasks {
            let pair = higher.band.is_above(lower.band) && higher.core == lower.core;
            if pair && lower.priority < higher.priority {
                errors.rule(format!(
                    "{} task `{}` has priority {}, above {} task `{}` at {}",
                    lower.band.label(),
                    lower.name,
                    lower.priority,
                    higher.band.label(),
                    higher.name,
                    higher.priority
                ));
            }
        }
    }
}

fn check_permissions(manifest: &Manifest, errors: &mut Errors) {
    for task in &manifest.tasks {
        for target in &task.sends_to {
            let Some(receiver) = manifest.task(target) else {
                errors.rule(format!(
                    "task `{}` sends to unknown task `{target}`",
                    task.name
                ));
                continue;
            };
            if receiver.priority >= task.priority {
                errors.rule(format!(
                    "task `{}` sends to `{target}`, which does not have a higher priority",
                    task.name
                ));
            }
        }
        for target in &task.posts_to {
            let Some(receiver) = manifest.task(target) else {
                errors.rule(format!(
                    "task `{}` posts to unknown task `{target}`",
                    task.name
                ));
                continue;
            };
            if receiver.band.is_above(task.band) {
                errors.rule(format!(
                    "{} task `{}` posts to {} task `{target}`",
                    task.band.label(),
                    task.name,
                    receiver.band.label()
                ));
            }
        }
    }
}

fn check_cells(manifest: &Manifest, errors: &mut Errors) {
    for cell in &manifest.cells {
        let Some(writer) = manifest.task(&cell.writer) else {
            errors.rule(format!(
                "cell `{}` has unknown writer `{}`",
                cell.name, cell.writer
            ));
            continue;
        };
        if cell.words == 0 {
            errors.rule(format!("cell `{}` has a value of zero words", cell.name));
        }
        if let Some(slots) = cell.slots {
            let valid = slots.is_power_of_two() && (2..=65536).contains(&slots);
            if !valid {
                errors.rule(format!(
                    "ring `{}` has {slots} slots; a power of two from 2 to 65536 is required",
                    cell.name
                ));
            }
        }
        for reader_name in &cell.readers {
            check_reader(manifest, cell, writer.band, reader_name, errors);
        }
    }
}

fn check_reader(
    manifest: &Manifest,
    cell: &crate::manifest::Cell,
    writer_band: Band,
    reader_name: &str,
    errors: &mut Errors,
) {
    if reader_name == cell.writer {
        errors.rule(format!("cell `{}` lists its writer as a reader", cell.name));
        return;
    }
    let Some(reader) = manifest.task(reader_name) else {
        errors.rule(format!(
            "cell `{}` has unknown reader `{reader_name}`",
            cell.name
        ));
        return;
    };
    if reader.band.is_above(writer_band) {
        errors.rule(format!(
            "{} task `{reader_name}` reads cell `{}`, which {} task `{}` writes",
            reader.band.label(),
            cell.name,
            writer_band.label(),
            cell.writer
        ));
    }
}

/// Refuses a polling period of zero, and a peripheral that has both a polling period and its
/// interrupt in the manifest (SPH-BLD-028).
fn check_polling(manifest: &Manifest, errors: &mut Errors) {
    for peripheral in &manifest.peripherals {
        let Some(period) = peripheral.poll_us else {
            continue;
        };
        if period == 0 {
            errors.rule(format!(
                "peripheral `{}` has a polling period of zero",
                peripheral.name
            ));
        }
        let Some(irq) = peripheral.irq else {
            continue;
        };
        let mut granted = false;
        for entry in &manifest.irqs {
            granted |= entry.irq == irq;
        }
        if granted {
            errors.rule(format!(
                "peripheral `{}` has both a polling period and interrupt {irq}",
                peripheral.name
            ));
        }
    }
}

/// Each source of a divided line has a number above the interrupt lines and a bit of its own, and no
/// interrupt entry names a divided line itself (SPH-BLD-035).
fn check_interrupt_sources(manifest: &Manifest, errors: &mut Errors) {
    let mut bits = BTreeSet::new();
    for source in &manifest.interrupt_sources {
        if source.bit > 31 || !bits.insert((source.line, source.bit)) {
            errors.rule(format!(
                "interrupt source `{}` has bit {} of line {}, which is out of range or used two times",
                source.name, source.bit, source.line
            ));
        }
        let mut clash = source.irq == source.line;
        for other in &manifest.interrupt_sources {
            clash |= other.line == source.irq;
        }
        if clash {
            errors.rule(format!(
                "interrupt source `{}` has number {}, which is an interrupt line",
                source.name, source.irq
            ));
        }
    }
    for irq in &manifest.irqs {
        let mut divided = false;
        for source in &manifest.interrupt_sources {
            divided |= source.line == irq.irq;
        }
        if divided {
            errors.rule(format!(
                "interrupt {} is a line that the board divides into sources; a task owns a source",
                irq.irq
            ));
        }
    }
}

fn check_irqs(manifest: &Manifest, errors: &mut Errors) {
    check_interrupt_sources(manifest, errors);
    let mut numbers = BTreeSet::new();
    for irq in &manifest.irqs {
        // Each core has its own interrupt controller (SPH-MC-002).
        let core = manifest.core_of(&irq.owner).unwrap_or(0);
        let fresh = numbers.insert((core, irq.irq));
        if !fresh {
            errors.rule(format!("interrupt {} is declared two times", irq.irq));
        }
        if manifest.task(&irq.owner).is_none() {
            errors.rule(format!(
                "interrupt {} has unknown owner `{}`",
                irq.irq, irq.owner
            ));
        }
        let reserved = irq.bit > 30 || irq.bit == manifest.fault_bit;
        if reserved {
            errors.rule(format!(
                "interrupt {} uses bit {}, which is out of range or the fault bit",
                irq.irq, irq.bit
            ));
        }
    }
}

/// Each DMA buffer has a known owner, a size, and a bus master that the family declares for the task
/// data area (SPH-BLD-018).
fn check_dma_buffers(manifest: &Manifest, errors: &mut Errors) {
    for buffer in &manifest.dma_buffers {
        if manifest.task(&buffer.owner).is_none() {
            errors.rule(format!(
                "DMA buffer `{}` has unknown owner `{}`",
                buffer.name, buffer.owner
            ));
        }
        if buffer.bytes == 0 {
            errors.rule(format!("DMA buffer `{}` has no bytes", buffer.name));
        }
        if !manifest.dma_masters.contains(&buffer.master) {
            errors.rule(format!(
                "DMA buffer `{}`: the family declares no bus master `{}` for the task data area",
                buffer.name, buffer.master
            ));
        }
        check_buffer_master(manifest, buffer, errors);
        if !master_name_fits(&buffer.master) {
            errors.rule(format!(
                "DMA buffer `{}`: the bus master name `{}` is not 1 to {} bytes of printable ASCII \
                 (SPH-BLD-042)",
                buffer.name,
                buffer.master,
                hs_sophron_table::DMA_MASTER_LEN
            ));
        }
    }
}

/// The peripherals and the DMA buffers of the bus masters of one access domain belong to one task
/// (SPH-BLD-056). A block buffer belongs to its block driver task here: the device of that task moves
/// the blocks, and the client shares the buffer with it (SPH-BLD-030).
fn check_dma_domains(manifest: &Manifest, family: &Family, errors: &mut Errors) {
    for domain in &family.dma_domains {
        let holders = domain_holders(manifest, &domain.masters);
        let Some((first_task, first_item)) = holders.first() else {
            continue;
        };
        for (task, item) in holders.iter().skip(1) {
            if task != first_task {
                errors.rule(format!(
                    "the bus masters `{}` share one access domain, and two tasks hold them: {first_item} \
                     belongs to `{first_task}`, and {item} belongs to `{task}`",
                    domain.masters.join("`, `")
                ));
            }
        }
    }
}

/// Gives each peripheral, DMA buffer and block buffer of the bus masters `masters`, with the task
/// that holds it, in the order of the manifest.
fn domain_holders(manifest: &Manifest, masters: &[String]) -> Vec<(String, String)> {
    let mut holders = Vec::new();
    for peripheral in &manifest.peripherals {
        if masters.contains(&peripheral.name) {
            holders.push((
                peripheral.owner.clone(),
                format!("peripheral `{}`", peripheral.name),
            ));
        }
    }
    for buffer in &manifest.dma_buffers {
        if masters.contains(&buffer.master) {
            holders.push((
                buffer.owner.clone(),
                format!("DMA buffer `{}` of `{}`", buffer.name, buffer.master),
            ));
        }
    }
    for buffer in &manifest.block_buffers {
        let Some(master) = &buffer.master else {
            continue;
        };
        if masters.contains(master) {
            holders.push((
                buffer.driver.clone(),
                format!("block buffer `{}` of `{master}`", buffer.name),
            ));
        }
    }
    holders
}

/// The image identity fits the fields of the image metadata record, the revision is a git commit,
/// and each board name fits its field (SPH-BLD-009).
/// Refuses a network address that is not an IPv4 address with a prefix length, that is not a
/// unicast host address of its prefix, or that no owner of `eth` takes (SPH-BLD-043).
fn check_network(manifest: &Manifest, errors: &mut Errors) {
    let Some(network) = &manifest.network else {
        return;
    };
    let Some((bytes, prefix)) = network.parts() else {
        errors.rule(format!(
            "the network address `{}` is not an IPv4 address with a prefix length",
            network.address
        ));
        return;
    };
    if !is_unicast_host(u32::from_be_bytes(bytes), prefix) {
        errors.rule(format!(
            "the network address `{}` is not a unicast host address of its prefix",
            network.address
        ));
    }
    let mut owned = false;
    for peripheral in &manifest.peripherals {
        owned |= peripheral.name == "eth";
    }
    if !owned {
        errors.rule(String::from(
            "the manifest gives a network address, and no task owns `eth`",
        ));
    }
}

/// Tells whether `address` is a unicast host address of a prefix of `prefix` bits: not in
/// 0.0.0.0/8, 127.0.0.0/8 or 224.0.0.0/3, and neither the network address nor the broadcast
/// address of a prefix of 30 bits or fewer.
fn is_unicast_host(address: u32, prefix: u8) -> bool {
    let first = address >> 24;
    let reserved = first == 0 || first == 127 || first >= 224;
    if reserved || prefix == 0 {
        return false;
    }
    if prefix >= 31 {
        return true;
    }
    let host_mask = u32::MAX >> prefix;
    let host = address & host_mask;
    host != 0 && host != host_mask
}

fn check_image_identity(manifest: &Manifest, errors: &mut Errors) {
    let Some(image) = &manifest.image else {
        return;
    };
    let fields = [("name", &image.name, 32), ("version", &image.version, 32)];
    for (key, value, limit) in fields {
        let fits = !value.is_empty() && value.len() <= limit;
        if !fits {
            errors.rule(format!("the image {key} has 1 to {limit} bytes"));
        }
    }
    let mut hexadecimal = true;
    for byte in image.revision.bytes() {
        hexadecimal &= byte.is_ascii_hexdigit();
    }
    let commit = image.revision.len() == 40 && hexadecimal;
    if !commit {
        errors.rule(String::from(
            "the image revision is a git commit of 40 hexadecimal digits",
        ));
    }
    for board in &manifest.boards {
        if board.name.len() > 32 {
            errors.rule(format!(
                "the board name `{}` is longer than 32 bytes",
                board.name
            ));
        }
    }
}

/// Each client of a block driver task may send to it, is not a safety task of a QM driver, and has a
/// range of blocks that overlaps the range of no other client of the driver (SPH-BLD-029).
fn check_block_clients(manifest: &Manifest, errors: &mut Errors) {
    for (index, entry) in manifest.block_clients.iter().enumerate() {
        let (Some(driver), Some(client)) =
            (manifest.task(&entry.driver), manifest.task(&entry.client))
        else {
            errors.rule(format!(
                "block client `{}` of `{}` names an unknown task",
                entry.client, entry.driver
            ));
            continue;
        };
        if !client.sends_to.contains(&driver.name) {
            errors.rule(format!(
                "block client `{}` may not send to its block driver task `{}`",
                client.name, driver.name
            ));
        }
        if client.band.is_above(driver.band) {
            errors.rule(format!(
                "block client `{}` is a {} task and its block driver task `{}` is a {} task",
                client.name,
                client.band.label(),
                driver.name,
                driver.band.label()
            ));
        }
        if entry.blocks == 0 {
            errors.rule(format!(
                "block client `{}` of `{}` has no blocks",
                client.name, driver.name
            ));
        }
        for other in manifest.block_clients.iter().skip(index.saturating_add(1)) {
            if other.driver == entry.driver && ranges_overlap(entry, other) {
                errors.rule(format!(
                    "the block ranges of clients `{}` and `{}` of `{}` overlap",
                    entry.client, other.client, entry.driver
                ));
            }
        }
    }
}

/// Tells whether the block ranges of two clients overlap.
fn ranges_overlap(
    first: &crate::manifest::BlockClient,
    second: &crate::manifest::BlockClient,
) -> bool {
    let first_end = u64::from(first.first_block).saturating_add(u64::from(first.blocks));
    let second_end = u64::from(second.first_block).saturating_add(u64::from(second.blocks));
    u64::from(first.first_block) < second_end && u64::from(second.first_block) < first_end
}

/// Each shared block buffer is between a client and its block driver task of one band, holds at
/// least one block, and names a bus master that the family declares for the task data area
/// (SPH-BLD-030).
fn check_block_buffers(manifest: &Manifest, errors: &mut Errors) {
    for buffer in &manifest.block_buffers {
        let mut is_client = false;
        for entry in &manifest.block_clients {
            is_client |= entry.driver == buffer.driver && entry.client == buffer.client;
        }
        if !is_client {
            errors.rule(format!(
                "block buffer `{}`: `{}` is not a block client of `{}`",
                buffer.name, buffer.client, buffer.driver
            ));
        }
        let tasks = (manifest.task(&buffer.driver), manifest.task(&buffer.client));
        if let (Some(driver), Some(client)) = tasks {
            if driver.band != client.band {
                errors.rule(format!(
                    "block buffer `{}` is between tasks of different bands",
                    buffer.name
                ));
            }
        }
        if buffer.blocks == 0 {
            errors.rule(format!("block buffer `{}` holds no block", buffer.name));
        }
        if let Some(master) = &buffer.master {
            if !manifest.dma_masters.contains(master) {
                errors.rule(format!(
                    "block buffer `{}`: the family declares no bus master `{master}` for the task \
                     data area",
                    buffer.name
                ));
            }
        }
    }
}

/// A buffer for a peripheral with its own bus master belongs to the owner of that peripheral, and
/// does not go through a DMA task: the peripheral moves its data itself (SPH-PORT-045).
fn check_buffer_master(
    manifest: &Manifest,
    buffer: &crate::manifest::DmaBuffer,
    errors: &mut Errors,
) {
    for peripheral in &manifest.peripherals {
        let named = peripheral.name == buffer.master;
        let own = peripheral.bus_master.as_deref() == Some("own");
        if named && own && peripheral.owner != buffer.owner {
            errors.rule(format!(
                "DMA buffer `{}` is for `{}`, which moves its own data: the buffer shall belong to \
                 `{}`, the owner of `{}`",
                buffer.name, peripheral.name, peripheral.owner, peripheral.name
            ));
        }
    }
}

/// @relation(SPH-BLD-061, scope=function)
/// A DMA engine serves the buffers of its owner, as a driver task that owns the engine whole
/// (SPH-PORT-045), or the buffers of its clients, as a DMA task (SPH-PORT-044), and not both. A block
/// buffer belongs to its block driver task, as for the access domains (SPH-BLD-030).
fn check_engine_owners(manifest: &Manifest, errors: &mut Errors) {
    for peripheral in &manifest.peripherals {
        if peripheral.bus_master.as_deref() != Some("engine") {
            continue;
        }
        let mut holders: Vec<&String> = Vec::new();
        for buffer in &manifest.dma_buffers {
            if buffer.master == peripheral.name {
                holders.push(&buffer.owner);
            }
        }
        for buffer in &manifest.block_buffers {
            if buffer.master.as_deref() == Some(peripheral.name.as_str()) {
                holders.push(&buffer.driver);
            }
        }
        let owner_holds = holders.contains(&&peripheral.owner);
        let mut client = None;
        for holder in holders {
            if *holder != peripheral.owner {
                client = Some(holder);
            }
        }
        let Some(client) = client else {
            continue;
        };
        if owner_holds {
            errors.rule(format!(
                "DMA engine `{}` serves buffers of its owner `{}` and of `{client}`: an engine serves \
                 its owner alone or the buffers of its clients",
                peripheral.name, peripheral.owner
            ));
        }
    }
}

/// Tells whether a bus master name fits the field of the list of DMA buffers: 1 to 16 bytes of
/// printable ASCII (SPH-BLD-042).
fn master_name_fits(name: &str) -> bool {
    if name.is_empty() || name.len() > hs_sophron_table::DMA_MASTER_LEN {
        return false;
    }
    for byte in name.bytes() {
        if !byte.is_ascii_graphic() {
            return false;
        }
    }
    true
}

/// Each task needs a free notification bit for its timer (SPH-BLD-017).
fn check_timer_bits(manifest: &Manifest, errors: &mut Errors) {
    for task in &manifest.tasks {
        if manifest.timer_bit(task).is_none() {
            errors.rule(format!(
                "task `{}` has no free notification bit for its timer",
                task.name
            ));
        }
    }
}

/// @relation(SPH-BLD-062, scope=function)
/// Each peripheral has a known owner, a task memory area of a safety task has a safety task as its
/// owner (SPH-BLD-062), and no other task owns the card detect port of a peripheral.
fn check_peripherals(manifest: &Manifest, errors: &mut Errors) {
    for peripheral in &manifest.peripherals {
        let owner = manifest.task(&peripheral.owner);
        if owner.is_none() {
            errors.rule(format!(
                "peripheral `{}` has unknown owner `{}`",
                peripheral.name, peripheral.owner
            ));
        }
        let mut safety_owner = false;
        let mut core = 0;
        if let Some(task) = owner {
            safety_owner = task.band == Band::Safety;
            core = task.core;
        }
        if peripheral.task_area && core != 0 {
            errors.rule(format!(
                "task memory area `{}` belongs to task `{}` of core {core}; only a task of core 0 owns a task memory area",
                peripheral.name, peripheral.owner
            ));
        }
        if peripheral.safety_area && !safety_owner {
            errors.rule(format!(
                "task memory area `{}` is an area of a safety task, and task `{}` is not a safety task",
                peripheral.name, peripheral.owner
            ));
        }
        let Some(detect) = &peripheral.card_detect else {
            continue;
        };
        for owned in &manifest.peripherals {
            if owned.name == detect.port {
                errors.rule(format!(
                    "the card detect port `{}` of `{}` belongs to task `{}`",
                    detect.port, peripheral.name, owned.owner
                ));
            }
        }
    }
}
