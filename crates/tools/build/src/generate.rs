// @relation(SPH-BLD-005, SPH-BLD-006, SPH-BLD-007, SPH-BLD-008, SPH-BLD-010, SPH-BLD-013, SPH-BLD-014, SPH-BLD-034, SPH-PORT-024, SPH-PORT-026, SPH-PORT-041, SPH-PORT-042, SPH-BLD-015, SPH-BLD-017, SPH-BLD-018, SPH-BLD-019, SPH-BLD-020, SPH-BLD-021, SPH-BLD-022, SPH-BLD-023, SPH-BLD-024, SPH-BLD-025, SPH-BLD-026, SPH-BLD-027, SPH-BLD-009, SPH-BLD-028, SPH-BLD-031, SPH-SUP-011, SPH-PORT-017, SPH-ARCH-V7M-008, SPH-CELL-004, SPH-PORT-004, SPH-SHIM-038, SPH-MC-002, SPH-MC-006, SPH-MC-040, SPH-BLD-036, SPH-PORT-068, SPH-BLD-037, SPH-BLD-038, SPH-BLD-043, SPH-BLD-045, SPH-BLD-058, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The outputs of the build tool.
//!
//! Every output is a function of the manifest only. Iteration follows manifest order, and no
//! output holds a time, a path or a host name (SPH-BLD-008).

use crate::devices::SystemOutputPin;
use crate::manifest::{Band, Manifest, Rules, Task};
use crate::regions::{Plan, Region, plan};
use hs_sophron_table::{
    Band as TableBand, IrqEntry, MPU_BACKGROUND_DISABLED, MPU_NAPOT, MPU_PMSAV8, NAME_LEN,
    RegionEntry, TableHeader, TaskEntry, encode, table_len,
};
use hs_sophron_task::{INTERRUPT_CAPACITY, MAX_TASKS, TASK_CAPACITY, TaskMask};
use std::fmt::Write as _;

/// The files that the build tool writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outputs {
    /// The image table bytes.
    pub table: Vec<u8>,
    /// The Rust start code: the table static, the cells, the typed handles and the entries.
    pub rust: String,
    /// The linker script that places each region.
    pub linker_script: String,
    /// A readable report of the region plan.
    pub region_report: String,
    /// The declarations that each task image shares: the task indices and notification bits, and
    /// the handle types. They hold no storage.
    pub declarations: String,
    /// The start code of a host executable whose tasks are in a `no_std` library: the image table,
    /// the cells, the handle constructors and the host entries. It names the handle types of the
    /// declarations without a path, so the including module imports them (SPH-PORT-004). Empty
    /// for a target with a memory protection unit.
    pub host_start: String,
    /// One image for each task, for a target with a memory protection unit (SPH-BLD-010). Empty
    /// for the host port, which links one process.
    pub tasks: Vec<TaskImage>,
    /// One kernel executable for each board, for a target with a memory protection unit
    /// (SPH-PORT-024). Empty for the host port.
    pub kernels: Vec<KernelImage>,
    /// The peripherals of the tasks, for each kernel executable (SPH-PORT-026). The including module
    /// names its chip layer `chip`. The file gives constant `SOPHRON_TASK_PERIPHERALS`, which holds
    /// the result of `chip::task_peripheral` for each peripheral that the manifest gives to a task.
    /// A peripheral that the chip layer does not support stops the build with a message that names
    /// it.
    pub task_peripherals: String,
    /// The image table part and the kernel inputs of each core other than core 0 (SPH-MC-040).
    /// Empty for a system of one core.
    pub cores: Vec<CoreOutputs>,
}

/// The kernel inputs of a core other than core 0 (SPH-MC-040). Its kernel binary includes
/// `sophron_generated_core<N>.rs` and `task_peripherals_core<N>.rs`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoreOutputs {
    /// The index of the core.
    pub core: u8,
    /// The image table part of the core (SPH-MC-006).
    pub table: Vec<u8>,
    /// The Rust source of the kernel of the core: its table static and its task indices.
    pub rust: String,
    /// The peripherals of the tasks of the core.
    pub task_peripherals: String,
}

/// The build inputs of the kernel executable of one board (SPH-PORT-024).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KernelImage {
    /// The board name. The kernel binary of core 0 of the board is `kernel-<board>`, and of core N
    /// `kernel-<board>-core<N>`.
    pub board: String,
    /// The core of the kernel executable (SPH-MC-002).
    pub core: u8,
    /// The chip layer that the binary shall link.
    pub chip: String,
    /// The linker script: the kernel code and data areas of the board.
    pub linker_script: String,
    /// The controlled pins and the safe-state stops of the board, which the kernel binary includes
    /// as `board_<board>.rs` (SPH-BLD-031).
    pub board_source: String,
}

/// Writes the inputs of each task image and each kernel image into `out_dir`, and prints the cargo
/// instructions that link each binary with its own linker script (SPH-BLD-010, SPH-PORT-024). A
/// package that holds one binary for each task and one binary `kernel-<board>` for each board calls
/// this from its build script. The binary of task `name` includes `start_<name>.rs`, and each kernel
/// binary includes `task_peripherals.rs` (SPH-PORT-026).
///
/// # Errors
///
/// Gives the error of a file that cannot be written.
pub fn emit_task_images(outputs: &Outputs, out_dir: &std::path::Path) -> std::io::Result<()> {
    emit_images(outputs, out_dir, None)
}

/// Writes the inputs of each task image and each kernel image of core `core` into `out_dir`, and
/// prints the cargo instructions that link each of its binaries with its own linker script
/// (SPH-BLD-036). A package that holds only the binaries of one core, built for the instruction set
/// of that core, calls this from its build script.
///
/// # Errors
///
/// Gives the error of a file that cannot be written.
pub fn emit_core_images(
    outputs: &Outputs,
    out_dir: &std::path::Path,
    core: u8,
) -> std::io::Result<()> {
    emit_images(outputs, out_dir, Some(core))
}

/// Tells whether the images of core `core` are wanted: each core when `only` is `None`.
fn wanted(only: Option<u8>, core: u8) -> bool {
    let Some(only) = only else {
        return true;
    };
    only == core
}

/// Writes the image inputs of each core, or of core `only`, and links each binary.
fn emit_images(
    outputs: &Outputs,
    out_dir: &std::path::Path,
    only: Option<u8>,
) -> std::io::Result<()> {
    let mut files = vec![
        (
            String::from("declarations.rs"),
            outputs.declarations.clone(),
        ),
        (
            String::from("task_peripherals.rs"),
            outputs.task_peripherals.clone(),
        ),
    ];
    for image in &outputs.tasks {
        if !wanted(only, image.core) {
            continue;
        }
        let script = format!("task_{}.ld", image.name);
        files.push((script.clone(), image.linker_script.clone()));
        files.push((format!("start_{}.rs", image.name), image.rust.clone()));
        println!("cargo::rustc-link-arg-bin={}=-T{script}", image.name);
    }
    for kernel in &outputs.kernels {
        if !wanted(only, kernel.core) {
            continue;
        }
        let stem = kernel.stem();
        let script = format!("kernel_{stem}.ld");
        files.push((script.clone(), kernel.linker_script.clone()));
        files.push((format!("board_{stem}.rs"), kernel.board_source.clone()));
        println!("cargo::rustc-link-arg-bin={}=-T{script}", kernel.binary());
    }
    for core in &outputs.cores {
        files.push((
            format!("sophron_generated_core{}.rs", core.core),
            core.rust.clone(),
        ));
        files.push((
            format!("task_peripherals_core{}.rs", core.core),
            core.task_peripherals.clone(),
        ));
    }
    for (name, content) in files {
        let written = std::fs::write(out_dir.join(name), content);
        let Ok(()) = written else {
            return written;
        };
    }
    println!("cargo::rustc-link-search={}", out_dir.display());
    Ok(())
}

impl KernelImage {
    /// The name of the kernel binary: `kernel-<board>` for core 0, `kernel-<board>-core<N>` for core
    /// N.
    pub fn binary(&self) -> String {
        if self.core == 0 {
            return format!("kernel-{}", self.board);
        }
        format!("kernel-{}-core{}", self.board, self.core)
    }

    /// The stem of the files of the kernel binary: `<board>` for core 0, `<board>_core<N>` for core N.
    pub fn stem(&self) -> String {
        if self.core == 0 {
            return self.board.clone();
        }
        format!("{}_core{}", self.board, self.core)
    }
}

/// The build inputs of one task image (SPH-BLD-010). They depend only on the regions, the cells
/// and the identity of that task (SPH-BLD-013).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskImage {
    /// The task name.
    pub name: String,
    /// The core of the task (SPH-MC-002).
    pub core: u8,
    /// The linker script: the code and data regions, the stack, and the cell addresses.
    pub linker_script: String,
    /// The start code: the entry point, the handles and the call of the entry function.
    pub rust: String,
}

/// Generates every output of a validated manifest.
///
/// # Errors
///
/// Gives the messages of the region plan when it fails.
pub fn generate(manifest: &Manifest) -> Result<Outputs, Vec<String>> {
    let refused = release_grant_errors(manifest);
    if !refused.is_empty() {
        return Err(refused);
    }
    let planned = plan(manifest);
    let Ok(plan) = planned else {
        return Err(errors_of(planned));
    };
    let first = manifest.for_core(0);
    let first_plan = plan_of_core(manifest, &plan, 0);
    let table = encode_table(&first, &first_plan, 0);
    let mut tasks = Vec::new();
    let mut kernels = Vec::new();
    let mut cores = Vec::new();
    let has_mpu = manifest.target.region_limit > 0;
    for core in manifest.active_cores() {
        if core == 0 {
            continue;
        }
        let view = manifest.for_core(core);
        let core_plan = plan_of_core(manifest, &plan, core);
        let core_table = encode_table(&view, &core_plan, core);
        cores.push(CoreOutputs {
            core,
            rust: rust_source(&view, &core_table),
            task_peripherals: task_peripherals(&view),
            table: core_table,
        });
    }
    if has_mpu {
        for (task, regions) in manifest.tasks.iter().zip(plan.tasks.iter()) {
            let view = manifest.for_core(task.core);
            let core_plan = plan_of_core(manifest, &plan, task.core);
            tasks.push(task_image(&view, task, regions, &core_plan.tasks));
        }
        kernels = kernel_images(manifest, &plan);
    }
    Ok(Outputs {
        rust: rust_source(&first, &table),
        linker_script: linker_script(manifest, &plan),
        region_report: region_report(manifest, &plan),
        declarations: declarations(manifest),
        host_start: host_start(&first, &table),
        task_peripherals: task_peripherals(&first),
        tasks,
        kernels,
        table,
        cores,
    })
}

/// Gives the kernel inputs of each core of each board (SPH-PORT-024, SPH-MC-040).
fn kernel_images(manifest: &Manifest, plan: &Plan) -> Vec<KernelImage> {
    let status = monitor_status(plan);
    let mut kernels = Vec::new();
    for board in &manifest.boards {
        for core in manifest.active_cores() {
            let Some((code, data)) = board.areas_of(core) else {
                continue;
            };
            let core_status = if core == 0 { status } else { None };
            kernels.push(KernelImage {
                board: board.name.clone(),
                core,
                chip: board.chip.clone(),
                linker_script: kernel_linker_script(board, core, code, data, core_status),
                board_source: board_source(manifest, plan, board, core),
            });
        }
    }
    kernels
}

/// Gives the regions of the tasks of core `core`, in manifest order: the plan of its kernel
/// (SPH-MC-002).
fn plan_of_core(manifest: &Manifest, plan: &Plan, core: u8) -> Plan {
    let mut tasks = Vec::new();
    for (task, regions) in manifest.tasks.iter().zip(plan.tasks.iter()) {
        if task.core == core {
            tasks.push(regions.clone());
        }
    }
    Plan { tasks }
}

/// The controlled pins of a board and the peripherals that its safe state stops, each checked by the
/// chip layer in a constant (SPH-BLD-031). The including module names its chip layer `chip`.
fn board_source(
    manifest: &Manifest,
    plan: &Plan,
    board: &crate::manifest::KernelBoard,
    core: u8,
) -> String {
    let mut out =
        String::from("// Generated by sophron-build from the board declaration. Do not edit.\n\n");
    write_image_meta(manifest, board, &mut out);
    // The controlled pins, the safe-state stops and the fault pins belong to the kernel of core 0,
    // which owns the hardware (SPH-MC-003).
    let (controlled, stops, faults) = if core == 0 {
        (
            board.controlled_pins.clone(),
            board.safe_state_stops.clone(),
            board.fault_pins.clone(),
        )
    } else {
        (Vec::new(), Vec::new(), Vec::new())
    };
    let _ = writeln!(
        out,
        "/// The kernel executable links the chip layer of its board declaration (SPH-BLD-034).\n#[allow(clippy::panic, reason = \"a panic in a constant stops the build\")]\nconst _: () = if !hs_sophron_shim_core::same_name(chip::CHIP_NAME, \"{0}\") {{\n    panic!(\"board `{1}` declares chip layer `{0}`, and the kernel executable links another chip layer\")\n}};\n",
        board.chip, board.name
    );
    out.push_str("/// The controlled pins of the board, with their inactive states (SPH-BLD-031).\n#[allow(clippy::panic, reason = \"a panic in a constant stops the build\")]\nconst SOPHRON_CONTROLLED_PINS: &[chip::ControlledPin] = &[\n");
    for pin in &controlled {
        let _ = writeln!(
            out,
            "    if let Some(pin) = chip::controlled_pin(\"{0}\", {1}, \"{2}\", \"{3}\") {{\n        pin\n    }} else {{\n        panic!(\"the chip layer does not support controlled pin `{4}`: pin {1} of `{0}`, level `{2}`, pull `{3}`\")\n    }},",
            pin.port, pin.pin, pin.level, pin.pull, pin.name
        );
    }
    out.push_str("];\n\n/// The peripherals that the safe-state operation stops (SPH-BLD-031).\n#[allow(clippy::panic, reason = \"a panic in a constant stops the build\")]\nconst SOPHRON_SAFE_STATE_STOPS: &[chip::Stop] = &[\n");
    for name in &stops {
        let _ = writeln!(
            out,
            "    if let Some(stop) = chip::safe_state_stop(\"{name}\") {{\n        stop\n    }} else {{\n        panic!(\"the chip layer cannot stop peripheral `{name}` in the safe state\")\n    }},"
        );
    }
    out.push_str("];\n");
    write_fault_pins(&faults, &mut out);
    write_oscillator(board, &mut out);
    write_debug_safe_state(board, &mut out);
    write_dma_buffers(manifest, plan, board, core, &mut out);
    write_core_vectors(manifest, board, core, &mut out);
    write_task_areas(manifest, core, &mut out);
    write_board_areas(board, &mut out);
    out
}

/// @relation(SPH-BLD-062, scope=function)
/// Writes the task memory areas of the board with their kinds. The kernel gives them to the shim
/// core, which refuses a device region of a task against them as against the areas of the chip layer
/// (SPH-SHIM-072, SPH-PORT-111).
fn write_board_areas(board: &crate::manifest::KernelBoard, out: &mut String) {
    let mut all = Vec::new();
    let mut safety = Vec::new();
    let mut read_only = Vec::new();
    for area in &board.task_areas {
        all.push(area);
        if area.is_safety() {
            safety.push(area);
        }
        if area.is_read_only() {
            read_only.push(area);
        }
    }
    out.push_str("\n/// The task memory areas of the board, with their kinds (SPH-BLD-062).\npub(crate) const SOPHRON_BOARD_AREAS: hs_sophron_shim_core::DeviceAreas<'static> = hs_sophron_shim_core::DeviceAreas {\n");
    for (field, areas) in [("all", all), ("safety", safety), ("read_only", read_only)] {
        let _ = writeln!(out, "    {field}: &[");
        for area in areas {
            let _ = writeln!(
                out,
                "        hs_sophron_shim_core::Area {{ base: 0x{:08x}, size: 0x{:08x} }},",
                area.base, area.size
            );
        }
        out.push_str("    ],\n");
    }
    out.push_str("};\n\n/// The task memory areas of the family and of the board, which the kernel gives to the shim\n/// core at boot (SPH-BLD-057, SPH-BLD-062).\npub(crate) const SOPHRON_BOOT_AREAS: hs_sophron_shim_core::BootAreas<'static> = hs_sophron_shim_core::BootAreas {\n    memory: SOPHRON_TASK_AREAS,\n    board: SOPHRON_BOARD_AREAS,\n};\n");
}

/// @relation(SPH-BLD-057, scope=function)
/// Writes the task memory areas that the family assigns to core `core`: the task code area, the task
/// data area of the core, and the shared area when the family has one. The kernel gives them to the
/// shim core, which refuses a region of a task outside them (SPH-SHIM-072).
fn write_task_areas(manifest: &Manifest, core: u8, out: &mut String) {
    let target = &manifest.target;
    let mut areas = vec![(target.flash_base, target.flash_size)];
    if let Some(data) = target.data_of(core) {
        areas.push(data);
    }
    if let Some(shared) = target.shared_data {
        areas.push(shared);
    }
    out.push_str("\n/// The task memory areas of the core, from the family declaration (SPH-BLD-057).\npub(crate) const SOPHRON_TASK_AREAS: &[hs_sophron_shim_core::Area] = &[\n");
    for (base, size) in areas {
        let _ = writeln!(
            out,
            "    hs_sophron_shim_core::Area {{ base: 0x{base:08x}, size: 0x{size:08x} }},"
        );
    }
    out.push_str("];\n");
}

/// @relation(SPH-BLD-042, scope=function)
/// @relation(SPH-BLD-046, scope=function)
/// Writes the list of DMA buffers of the kernel as a static in the section `.sophron.dma`, in the
/// layout of `hs_sophron_table::encode_dma`: for core 0, the bus master, the base and the size of
/// each DMA buffer, which a chip layer with a bus-level access controller opens to that bus master
/// only; for each other core, an empty list (SPH-BLD-042). The kernel reads the static from the
/// `.sophron.dma` section. It also writes the check that the DMA isolation of the board is the
/// claim of the chip layer (SPH-BLD-046).
fn write_dma_buffers(
    manifest: &Manifest,
    plan: &Plan,
    board: &crate::manifest::KernelBoard,
    core: u8,
    out: &mut String,
) {
    let mut entries = Vec::new();
    if core == 0 {
        for buffer in &manifest.dma_buffers {
            let Some(owner) = manifest.task_index(&buffer.owner) else {
                continue;
            };
            let Some(regions) = plan.tasks.get(owner) else {
                continue;
            };
            let label = format!("dma.{}", buffer.name);
            if let Some(region) = region_labelled(regions, &label) {
                entries.push((buffer.master.as_str(), region.base, region.size));
            }
        }
    }
    let mut bytes = vec![0u8; hs_sophron_table::dma_len(entries.len())];
    // The validation refuses a bus master name that the layout cannot hold, so the list encodes.
    let length = hs_sophron_table::encode_dma(&entries, &mut bytes).unwrap_or(0);
    bytes.truncate(length);
    let _ = write!(
        out,
        "\n/// The DMA buffers of each bus master in the layout of SPH-BLD-042: the bus master, the base and\n/// the size of each.\n#[used]\n#[unsafe(no_mangle)]\n#[unsafe(link_section = \".sophron.dma\")]\npub static SOPHRON_DMA_BUFFERS: [u8; {}] = [",
        bytes.len()
    );
    for (index, byte) in bytes.iter().enumerate() {
        if index % 16 == 0 {
            out.push_str("\n   ");
        }
        let _ = write!(out, " 0x{byte:02x},");
    }
    out.push_str("\n];\n");
    let _ = writeln!(
        out,
        "\n/// The board declares the DMA isolation that the chip layer claims (SPH-BLD-046).\n#[allow(clippy::panic, reason = \"a panic in a constant stops the build\")]\nconst _: () = if {2}chip::DMA_ISOLATION {{\n    panic!(\"board `{1}` declares dma_isolation = {0}, and its chip layer claims otherwise\")\n}};",
        board.dma_isolation,
        board.name,
        if board.dma_isolation { "!" } else { "" }
    );
}

/// The offset of the vector table from the base of the kernel code when the boot block is first:
/// after the image metadata record, and aligned to the size of a table of 256 vectors (SPH-BLD-040).
const VECTORS_AFTER_BOOT_BLOCK: u32 = 0x800;

/// @relation(SPH-BLD-040, SPH-BLD-055, scope=function)
/// Writes the boot block at the base of the kernel code, the image metadata record at its offset, and
/// the vector table after the record (SPH-BLD-040).
fn write_boot_block_first(out: &mut String) {
    // Each section of a fixed place fills up to the next one, so that no byte between them is in no
    // section (SPH-BLD-055). The link fails when a section is longer than its place.
    let _ = writeln!(
        out,
        "  .sophron.boot_block ORIGIN(FLASH) : {{ KEEP(*(.sophron.boot_block)) . = ORIGIN(FLASH) + 0x{META_OFFSET:x}; }} > FLASH"
    );
    let _ = writeln!(
        out,
        "  ASSERT(SIZEOF(.sophron.boot_block) <= 0x{META_OFFSET:x}, \"the boot block of the chip reaches the image metadata record (SPH-BLD-040)\")"
    );
    let _ = writeln!(
        out,
        "  .sophron.meta ORIGIN(FLASH) + 0x{META_OFFSET:x} : {{ KEEP(*(.sophron.meta)) . = ORIGIN(FLASH) + 0x{VECTORS_AFTER_BOOT_BLOCK:x}; }} > FLASH"
    );
    let _ = writeln!(
        out,
        "  .vectors ORIGIN(FLASH) + 0x{VECTORS_AFTER_BOOT_BLOCK:x} : {{ LONG(__sophron_main_stack_top); KEEP(*(.sophron.vectors)) . = ALIGN(16); }} > FLASH"
    );
}

/// @relation(SPH-BLD-063, scope=function)
/// Writes the fault pins of the board as signal, port and pin. The list names no type of a chip
/// layer, so a chip layer with no fault pin needs no code for it; the kernel build of a chip with
/// fault pins checks the list in a constant (SPH-BLD-063).
fn write_fault_pins(pins: &[crate::board::FaultPin], out: &mut String) {
    out.push_str("\n/// The pins on which the chip signals a fault, as signal, port and pin (SPH-BLD-063).\n#[allow(dead_code, reason = \"a chip layer with no fault pin does not read it\")]\nconst SOPHRON_FAULT_PINS: &[(&str, &str, u8)] = &[\n");
    for pin in pins {
        let _ = writeln!(
            out,
            "    (\"{}\", \"{}\", {}),",
            pin.signal, pin.port, pin.pin
        );
    }
    out.push_str("];\n");
}

/// Writes the external oscillator of the board, which the chip layer checks in a constant
/// (SPH-BLD-041). Each core writes it, because the chip layer of each core can derive a clock from it.
fn write_oscillator(board: &crate::manifest::KernelBoard, out: &mut String) {
    out.push_str("\n/// The external oscillator of the board (SPH-BLD-041).\n#[allow(clippy::panic, dead_code, reason = \"a panic in a constant stops the build\")]\n");
    let Some(oscillator) = &board.oscillator else {
        out.push_str("const SOPHRON_OSCILLATOR: Option<chip::Oscillator> = None;\n");
        return;
    };
    let _ = writeln!(
        out,
        "const SOPHRON_OSCILLATOR: Option<chip::Oscillator> = Some(\n    if let Some(oscillator) = chip::oscillator({0}, \"{1}\") {{\n        oscillator\n    }} else {{\n        panic!(\"the chip layer does not serve the oscillator of board `{2}`: {0} Hz, mode `{1}`\")\n    }},\n);",
        oscillator.frequency_hz, oscillator.mode, board.name
    );
}

/// @relation(SPH-BLD-038, scope=function)
/// Writes whether the safe state of a debug build ends in the ROM bootloader. When it does, a
/// constant stops the build of a chip layer that cannot start its ROM bootloader (SPH-BLD-038).
fn write_debug_safe_state(board: &crate::manifest::KernelBoard, out: &mut String) {
    let _ = writeln!(
        out,
        "\n/// True when the safe state of a debug build ends in the ROM bootloader (SPH-BLD-038).\n#[allow(dead_code, reason = \"a chip layer with no ROM bootloader path does not read it\")]\nconst SOPHRON_DEBUG_BOOTLOADER: bool = {};",
        board.debug_bootloader
    );
    if !board.debug_bootloader {
        return;
    }
    let _ = writeln!(
        out,
        "\n/// The chip layer can start the ROM bootloader that the board states (SPH-BLD-038).\n#[allow(clippy::panic, reason = \"a panic in a constant stops the build\")]\nconst _: () = if !chip::STARTS_ROM_BOOTLOADER {{\n    panic!(\"board `{}` ends the safe state of a debug build in the ROM bootloader, and the chip layer cannot start it\")\n}};",
        board.name
    );
}

/// Writes, for the kernel of core 0, the base of the kernel code of each other core that runs a
/// task: the vector table that core 0 gives the core when it starts it (SPH-CHIP-RP2350-014). The
/// kernel of a chip layer of one core does not read it.
fn write_core_vectors(
    manifest: &Manifest,
    board: &crate::manifest::KernelBoard,
    core: u8,
    out: &mut String,
) {
    if core != 0 {
        return;
    }
    out.push_str("\n/// The vector table of the kernel of each other core that runs a task, in core order (SPH-MC-002).\n#[allow(dead_code, reason = \"a chip layer of one core starts no other core\")]\nconst SOPHRON_CORE_VECTORS: &[(u8, u32)] = &[");
    let mut riscv = false;
    for other in manifest.active_cores() {
        let Some((code, _)) = board.areas_of(other) else {
            continue;
        };
        if other != 0 {
            let _ = write!(out, "({other}, 0x{:08x}), ", code.base);
            riscv |= manifest
                .target
                .instruction_set_of(other)
                .starts_with("riscv");
        }
    }
    out.push_str("];\n");
    let _ = writeln!(
        out,
        "\n/// True when core 1 runs the RISC-V architecture (SPH-PORT-067, SPH-CHIP-RP2350-020).\n#[allow(dead_code, reason = \"a chip layer of one core starts no other core\")]\nconst SOPHRON_CORE1_RISCV: bool = {riscv};"
    );
}

/// The offset of the image metadata record from the start of the kernel image (SPH-LIB-IMG-007).
pub const META_OFFSET: u32 = 0x400;
/// The size of the image metadata record (SPH-LIB-IMG-006).
pub const META_LEN: usize = 180;

/// Gives the bytes of the image metadata record of the kernel image of a board (SPH-BLD-009,
/// SPH-LIB-IMG-006): the magic `SPHM`, format version 1, the name, the board, the version and the
/// revision in fixed fields padded with zero bytes, the SHA-256 of the manifest, and the security
/// version (SPH-LIB-IMG-010).
pub fn image_meta_bytes(manifest: &Manifest, board: &str) -> Option<[u8; META_LEN]> {
    let Some(image) = manifest.image.as_ref() else {
        return None;
    };
    let mut record: Vec<u8> = Vec::with_capacity(META_LEN);
    record.extend_from_slice(b"SPHM");
    record.extend_from_slice(&1u16.to_le_bytes());
    record.extend_from_slice(&[0, 0]);
    let fields = [
        (image.name.as_str(), 32_usize),
        (board, 32),
        (image.version.as_str(), 32),
        (image.revision.as_str(), 40),
    ];
    for (text, len) in fields {
        if text.len() > len {
            return None;
        }
        record.extend_from_slice(text.as_bytes());
        record.resize(
            record.len().saturating_add(len.saturating_sub(text.len())),
            0,
        );
    }
    record.extend_from_slice(&manifest.manifest_sha256);
    record.extend_from_slice(&image.security_version.to_le_bytes());
    let Ok(bytes) = <[u8; META_LEN]>::try_from(record) else {
        return None;
    };
    Some(bytes)
}

/// Writes the image metadata record of the kernel image of a board as a static in its own section,
/// which the kernel linker script places at [`META_OFFSET`] (SPH-BLD-009).
fn write_image_meta(manifest: &Manifest, board: &crate::manifest::KernelBoard, out: &mut String) {
    let Some(bytes) = image_meta_bytes(manifest, &board.name) else {
        return;
    };
    let _ = write!(
        out,
        "/// The image metadata record of the kernel image (SPH-BLD-009).\n#[used]\n#[unsafe(no_mangle)]\n#[unsafe(link_section = \".sophron.meta\")]\npub static SOPHRON_IMAGE_META: [u8; {META_LEN}] = ["
    );
    for (index, byte) in bytes.iter().enumerate() {
        if index % 16 == 0 {
            out.push_str("\n   ");
        }
        let _ = write!(out, " 0x{byte:02x},");
    }
    out.push_str("\n];\n\n");
}

/// Gives a message for each QM task with the fault report in a release build (SPH-BLD-023,
/// SPH-KRN-082).
fn release_grant_errors(manifest: &Manifest) -> Vec<String> {
    let mut errors = Vec::new();
    if manifest.debug_build {
        return errors;
    }
    for task in &manifest.tasks {
        let reports = task.grant_bits(false) & hs_sophron_table::GRANT_FAULT_REPORT != 0;
        if reports && task.band == crate::manifest::Band::Qm {
            errors.push(format!(
                "QM task `{}` has the fault report in a release build",
                task.name
            ));
        }
    }
    errors
}

/// Gives the messages of a failed region plan.
fn errors_of(result: Result<Plan, Vec<String>>) -> Vec<String> {
    let Err(errors) = result else {
        return Vec::new();
    };
    errors
}

fn bit_of(index: Option<usize>) -> TaskMask {
    let Some(index) = index else {
        return 0;
    };
    let Ok(shift) = u32::try_from(index) else {
        return 0;
    };
    TaskMask::from(1u8).checked_shl(shift).unwrap_or(0)
}

fn mask_of(manifest: &Manifest, names: &[String]) -> TaskMask {
    let mut mask = 0;
    for name in names {
        mask |= bit_of(manifest.task_index(name));
    }
    mask
}

fn name_bytes(name: &str) -> [u8; NAME_LEN] {
    let mut bytes = [0u8; NAME_LEN];
    for (target, source) in bytes.iter_mut().zip(name.bytes()) {
        *target = source;
    }
    bytes
}

fn table_band(band: Band) -> TableBand {
    if band == Band::Safety {
        return TableBand::Safety;
    }
    if band == Band::Qm {
        return TableBand::Qm;
    }
    TableBand::Unclaimed
}

fn to_u8(value: usize) -> u8 {
    u8::try_from(value).expect("validation bounds every count to 255")
}

/// @relation(SPH-KRN-088, scope=function)
/// Encodes the table part of core `core`, with the task capacity and the interrupt capacity that the
/// build used.
fn encode_table(manifest: &Manifest, plan: &Plan, core: u8) -> Vec<u8> {
    let mut tasks = Vec::new();
    let mut regions = Vec::new();
    for (task, task_regions) in manifest.tasks.iter().zip(plan.tasks.iter()) {
        tasks.push(TaskEntry {
            name: name_bytes(&task.name),
            band: table_band(task.band),
            priority: task.priority,
            first_region: to_u8(regions.len()),
            region_count: to_u8(task_regions.len()),
            restart_times: task.restart_times(),
            restart_window_s: task.restart_window_s(),
            budget_us: task.budget_us,
            stack_bytes: task.stack_bytes,
            send_mask: mask_of(manifest, &task.sends_to),
            post_mask: mask_of(manifest, &task.posts_to),
            period_us: task.period_us,
            period_budget_us: task.period_budget_us,
            grants: task.grant_bits(manifest.debug_build),
        });
        for region in task_regions {
            regions.push(RegionEntry {
                base: region.base,
                size: region.size,
                attributes: region.attributes,
            });
        }
    }
    let mut irqs = Vec::new();
    for irq in &manifest.irqs {
        irqs.push(IrqEntry {
            irq: irq.irq,
            owner: to_u8(manifest.task_index(&irq.owner).unwrap_or(0)),
            bits: 1u32 << irq.bit,
        });
    }
    let region_limit = manifest.target.region_limit_of(core);
    let header = TableHeader {
        task_count: 0,
        irq_count: 0,
        region_count: 0,
        region_limit,
        mpu_flags: mpu_flags(region_limit > 0, manifest.target.rules_of(core)),
        supervisor: to_u8(manifest.task_index(&manifest.supervisor).unwrap_or(0)),
        fault_bits: 1u32 << manifest.fault_bit,
        debug_image: manifest.debug_build,
        core,
        task_capacity: TASK_CAPACITY,
        interrupt_capacity: INTERRUPT_CAPACITY,
    };
    let length = table_len(to_u8(tasks.len()), to_u8(irqs.len()), to_u8(regions.len()));
    let mut bytes = vec![0u8; length];
    let written = encode(&header, &tasks, &irqs, &regions, &mut bytes);
    assert_eq!(written, Ok(length), "the buffer holds the table");
    bytes
}

fn upper(name: &str) -> String {
    name.to_ascii_uppercase()
}

fn pascal(name: &str) -> String {
    let mut result = String::new();
    for part in name.split('_') {
        let mut characters = part.chars();
        if let Some(first) = characters.next() {
            result.push(first.to_ascii_uppercase());
            result.push_str(characters.as_str());
        }
    }
    result
}

fn cell_type(cell: &crate::manifest::Cell) -> String {
    let Some(slots) = cell.slots else {
        return format!("hs_sophron_cell::Cell<{}, {}>", cell.value_type, cell.words);
    };
    format!(
        "hs_sophron_cell::Ring<{}, {}, {slots}>",
        cell.value_type, cell.words
    )
}

fn handle_type(cell: &crate::manifest::Cell, writer: bool) -> String {
    let kind = if cell.slots.is_some() { "Ring" } else { "Cell" };
    let role = if writer { "Writer" } else { "Reader" };
    let mut slots = String::new();
    if let Some(count) = cell.slots {
        slots = format!(", {count}");
    }
    format!(
        "hs_sophron_cell::{kind}{role}<'static, {}, {}{slots}>",
        cell.value_type, cell.words
    )
}

/// Gives the MPU flags of the image table: the default map disabled, and the region rules of the core
/// of the table part (SPH-BLD-007, SPH-PORT-068).
fn mpu_flags(has_mpu: bool, rules: Rules) -> u8 {
    if !has_mpu {
        return 0;
    }
    if rules == Rules::Pmsav8 {
        return MPU_BACKGROUND_DISABLED | MPU_PMSAV8;
    }
    if rules == Rules::Napot {
        return MPU_BACKGROUND_DISABLED | MPU_NAPOT;
    }
    MPU_BACKGROUND_DISABLED
}

fn rust_source(manifest: &Manifest, table: &[u8]) -> String {
    let mut out = String::new();
    out.push_str("// Generated by sophron-build from the system manifest. Do not edit.\n\n");
    write_table_static(&mut out, table);
    write_constants(manifest, &mut out);
    write_cells(manifest, &mut out);
    for task in &manifest.tasks {
        write_task_handles(manifest, task, &mut out);
    }
    write_host_entries(manifest, &mut out);
    out
}

/// The peripherals of the tasks, for each kernel executable (SPH-PORT-026). A task memory area of
/// the board is no peripheral of the chip layer: the chip layer neither serves nor resets it, so the
/// file names none (SPH-PORT-111).
fn task_peripherals(full: &Manifest) -> String {
    let mut chip_view = full.clone();
    chip_view.peripherals.clear();
    for peripheral in &full.peripherals {
        if !peripheral.task_area {
            chip_view.peripherals.push(peripheral.clone());
        }
    }
    let manifest = &chip_view;
    let mut out = String::new();
    out.push_str("// Generated by sophron-build from the system manifest. Do not edit.\n\n");
    write_peripheral_pins(manifest, &mut out);
    out.push_str("/// The chip layer description of each peripheral that the manifest gives to a task, with the\n/// pins of the board (SPH-PORT-026, SPH-BLD-037).\n#[allow(clippy::panic, reason = \"a panic in a constant stops the build\")]\nconst SOPHRON_TASK_PERIPHERALS: &[chip::TaskPeripheral] = &[\n");
    for (index, peripheral) in manifest.peripherals.iter().enumerate() {
        let _ = writeln!(
            out,
            "    {{\n        let Some(peripheral) = chip::task_peripheral(\"{0}\") else {{\n            panic!(\"the chip layer does not support peripheral `{0}`\")\n        }};\n        let Some(peripheral) = chip::with_pins(peripheral, &SOPHRON_PINS_{3}) else {{\n            panic!(\"the chip layer does not accept the pins of peripheral `{0}`\")\n        }};\n        let Some(peripheral) = chip::with_vbus_detect(peripheral, {1}) else {{\n            panic!(\"peripheral `{0}` states `vbus_detect` and is not a USB peripheral, or is a USB peripheral and does not state it\")\n        }};\n        let Some(peripheral) = chip::with_card_detect(peripheral, {2}) else {{\n            panic!(\"peripheral `{0}` states a card detect switch and is not a card controller\")\n        }};\n        let Some(peripheral) = chip::with_link(peripheral, {4}) else {{\n            panic!(\"the chip layer cannot serve the link of peripheral `{0}`, or `{0}` is not a network peripheral\")\n        }};\n        peripheral\n    }},",
            peripheral.name,
            vbus_argument(peripheral.vbus_detect),
            detect_argument(peripheral.card_detect.as_ref()),
            index,
            link_argument(peripheral.link)
        );
    }
    out.push_str("];\n");
    write_select_checks(manifest, &mut out);
    write_pin_count_checks(manifest, &mut out);
    write_interrupt_lines(manifest, &mut out);
    write_restart_resets(manifest, &mut out);
    write_held_pins(manifest, &mut out);
    write_band_checks(manifest, &mut out);
    write_area_checks(manifest, &mut out);
    out
}

/// Writes, for each peripheral of the manifest, the pins that the boards state for it, each checked
/// by the chip layer in a constant (SPH-BLD-037).
fn write_peripheral_pins(manifest: &Manifest, out: &mut String) {
    for (index, peripheral) in manifest.peripherals.iter().enumerate() {
        let _ = writeln!(
            out,
            "/// The pins of peripheral `{}` (SPH-BLD-037).\n#[allow(clippy::panic, reason = \"a panic in a constant stops the build\")]\nconst SOPHRON_PINS_{index}: [chip::BoardPin; {}] = [",
            peripheral.name,
            peripheral.pins.len()
        );
        for pin in &peripheral.pins {
            let _ = writeln!(
                out,
                "    if let Some(pin) = chip::board_pin(\"{0}\", {1}, {2}, \"{3}\") {{\n        pin\n    }} else {{\n        panic!(\"the chip layer does not support pin {1} of `{0}`, a pin of peripheral `{4}`, with function {2} and output `{3}`\")\n    }},",
                pin.port, pin.pin, pin.function, pin.output, peripheral.name
            );
        }
        out.push_str("];\n\n");
    }
}

/// Writes the polling period and the granted interrupt of a peripheral with an interrupt
/// (SPH-BLD-028).
fn write_wake_values(
    manifest: &Manifest,
    task: &Task,
    peripheral: &crate::manifest::Peripheral,
    out: &mut String,
) {
    if peripheral.irq.is_none() {
        return;
    }
    let _ = writeln!(
        out,
        "        {}_poll_us: {:?},",
        peripheral.name, peripheral.poll_us
    );
    let _ = writeln!(
        out,
        "        {}_irq: {},",
        peripheral.name,
        irq_argument(manifest, peripheral, task)
    );
}

/// Gives the interrupt of a peripheral and its notification bit as a Rust value, when the manifest
/// gives the interrupt to `task` (SPH-BLD-028).
fn irq_argument(
    manifest: &Manifest,
    peripheral: &crate::manifest::Peripheral,
    task: &Task,
) -> String {
    for irq in &manifest.irqs {
        let granted = Some(irq.irq) == peripheral.irq && irq.owner == task.name;
        if granted {
            return format!("Some(({}, 1 << {}))", irq.irq, irq.bit);
        }
    }
    String::from("None")
}

/// The card detect argument of `chip::with_card_detect` (SPH-BLD-025).
fn detect_argument(detect: Option<&crate::manifest::CardDetect>) -> String {
    let Some(detect) = detect else {
        return String::from("None");
    };
    format!("Some((\"{}\", {}))", detect.port, detect.pin)
}

/// The link argument of `chip::with_link`: the speed in Mbit/s and true for full duplex
/// (SPH-BLD-045).
fn link_argument(link: Option<crate::board::Link>) -> String {
    let Some(link) = link else {
        return String::from("None");
    };
    format!("Some(({}, {}))", link.speed_mbps, link.full_duplex)
}

/// The VBUS sensing argument of `chip::with_vbus_detect` (SPH-BLD-022).
fn vbus_argument(vbus_detect: Option<bool>) -> String {
    let Some(detect) = vbus_detect else {
        return String::from("None");
    };
    format!("Some({detect})")
}

/// Writes, for each task, the indices into `SOPHRON_TASK_PERIPHERALS` of the peripherals that the
/// chip layer resets when the task restarts: each peripheral of the task. The chip layer puts back
/// only the held pins of a GPIO port (SPH-SUP-011, SPH-BLD-026).
fn write_restart_resets(manifest: &Manifest, out: &mut String) {
    let _ = writeln!(
        out,
        "\n/// The peripherals that a restart of each task resets, as indices into\n/// `SOPHRON_TASK_PERIPHERALS` (SPH-SUP-011).\nconst SOPHRON_RESTART_RESETS: [&[u8]; {}] = [",
        manifest.tasks.len()
    );
    for task in &manifest.tasks {
        let mut indices = Vec::new();
        for (index, peripheral) in manifest.peripherals.iter().enumerate() {
            if peripheral.owner == task.name {
                indices.push(index.to_string());
            }
        }
        let _ = writeln!(out, "    &[{}],", indices.join(", "));
    }
    out.push_str("];\n");
}

/// Tells whether a peripheral of the manifest is a GPIO port.
fn is_gpio_port(peripheral: &crate::manifest::Peripheral) -> bool {
    peripheral.name.starts_with("gpio")
}

/// Gives the bits of the chip selects and of the interrupt lines on a GPIO port.
fn select_and_line_pins(manifest: &Manifest, port: &str) -> u64 {
    let mut bits = 0_u64;
    for device in &manifest.devices.spi {
        if device.device.select_port == port {
            bits |= 1_u64
                .checked_shl(u32::from(device.device.select_pin))
                .unwrap_or(0);
        }
    }
    for line in &manifest.lines {
        if line.line.port == port {
            bits |= 1_u64.checked_shl(u32::from(line.line.pin)).unwrap_or(0);
        }
    }
    for output in &manifest.outputs {
        if output.pin.port == port {
            bits |= 1_u64.checked_shl(u32::from(output.pin.pin)).unwrap_or(0);
        }
    }
    bits
}

/// Writes, for each peripheral of `SOPHRON_TASK_PERIPHERALS`, the pins that its owner holds: for a
/// GPIO port, each pin that is not a pin of a peripheral, a chip select, an output pin of the board or
/// the pin of an interrupt line; for another peripheral, none (SPH-BLD-026).
fn write_held_pins(manifest: &Manifest, out: &mut String) {
    let count = manifest.peripherals.len();
    let _ = writeln!(
        out,
        "\n/// The pins that the owner of each peripheral holds, which a restart of the owner puts back\n/// (SPH-BLD-026).\nconst SOPHRON_HELD_PINS: [u64; {count}] = ["
    );
    for peripheral in &manifest.peripherals {
        if !is_gpio_port(peripheral) {
            out.push_str("    0,\n");
            continue;
        }
        let pins = format!(
            "chip::port_pins(SOPHRON_TASK_PERIPHERALS, &[true; {count}], \"{}\")",
            peripheral.name
        );
        let others = select_and_line_pins(manifest, &peripheral.name);
        if others == 0 {
            let _ = writeln!(out, "    !{pins},");
            continue;
        }
        let _ = writeln!(out, "    !({pins} | 0x{others:x}),");
    }
    out.push_str("];\n");
}

/// Writes one constant for each GPIO port of a task, which stops the kernel build on a chip layer
/// that isolates only whole ports when the port holds a pin of a peripheral or of an interrupt line
/// of a task of a higher band (SPH-BLD-027).
fn write_band_checks(manifest: &Manifest, out: &mut String) {
    for port in &manifest.peripherals {
        let Some(owner) = manifest.task(&port.owner) else {
            continue;
        };
        if !is_gpio_port(port) {
            continue;
        }
        let mut counted = Vec::new();
        for peripheral in &manifest.peripherals {
            counted.push(higher_band(manifest, &peripheral.owner, owner.band).to_string());
        }
        let mut line_of_higher_band = false;
        for line in &manifest.lines {
            let on_port = line.line.port == port.name;
            line_of_higher_band |= on_port && higher_band(manifest, &line.owner, owner.band);
        }
        let _ = writeln!(
            out,
            "\n/// The port `{0}` holds no pin of a task of a higher band, or the chip layer isolates\n/// each pin (SPH-BLD-027).\n#[allow(clippy::panic, reason = \"a panic in a constant stops the build\")]\nconst _: () = if !chip::ISOLATES_EACH_PIN\n    && (chip::port_pins(SOPHRON_TASK_PERIPHERALS, &[{1}], \"{0}\") != 0 || {2})\n{{\n    panic!(\"port `{0}` of task `{3}` holds a pin of a task of a higher band, and the chip layer isolates only whole ports\")\n}};",
            port.name,
            counted.join(", "),
            line_of_higher_band,
            owner.name
        );
    }
}

/// @relation(SPH-BLD-059, scope=function)
/// Writes, for each peripheral of the manifest, the constants that stop the kernel build when the
/// board declares the peripheral read-only and no read-only area of the chip layer holds it, when it
/// shares a byte with a read-only area and the board does not declare it read-only, and when it
/// shares a byte with an area of a safety task and its owner is not a safety task (SPH-BLD-059).
fn write_area_checks(manifest: &Manifest, out: &mut String) {
    for peripheral in &manifest.peripherals {
        // The constant stops the build when the chip layer and the flag disagree: a read-only
        // peripheral lies inside a read-only area, and another peripheral shares no byte with one.
        let disagrees = if peripheral.read_only {
            format!(
                "!hs_sophron_shim_core::areas_hold(&chip::READ_ONLY_AREAS, 0x{:08x}, 0x{:x})",
                peripheral.base, peripheral.size
            )
        } else {
            format!(
                "hs_sophron_shim_core::areas_overlap(&chip::READ_ONLY_AREAS, 0x{:08x}, 0x{:x})",
                peripheral.base, peripheral.size
            )
        };
        let _ = writeln!(
            out,
            "\n/// Peripheral `{0}` is read-only exactly when a read-only area of the chip layer holds it\n/// (SPH-BLD-059).\n#[allow(clippy::panic, reason = \"a panic in a constant stops the build\")]\nconst _: () = if {1} {{\n    panic!(\"peripheral `{0}`: the board states `read_only = {2}`, and the chip layer does not agree\")\n}};",
            peripheral.name,
            disagrees,
            u8::from(peripheral.read_only)
        );
        if !is_safety_task(manifest, &peripheral.owner) {
            let _ = writeln!(
                out,
                "\n/// Peripheral `{0}` shares no byte with an area of a safety task, because its owner is not a\n/// safety task (SPH-BLD-059).\n#[allow(clippy::panic, reason = \"a panic in a constant stops the build\")]\nconst _: () = if hs_sophron_shim_core::areas_overlap(&chip::SAFETY_TASK_AREAS, 0x{1:08x}, 0x{2:x}) {{\n    panic!(\"peripheral `{0}` shares a byte with an area of a safety task, and task `{3}` is not a safety task\")\n}};",
                peripheral.name, peripheral.base, peripheral.size, peripheral.owner
            );
        }
    }
}

/// Tells whether the task `name` is a safety task. A name that the manifest does not hold is not, so
/// that the check of an area of a safety task stops the build.
fn is_safety_task(manifest: &Manifest, name: &str) -> bool {
    let Some(task) = manifest.task(name) else {
        return false;
    };
    task.band == Band::Safety
}

/// Tells whether the task `name` is of a higher band than `band`. A name that the manifest does not
/// hold counts as higher, so that the check stops the build.
fn higher_band(manifest: &Manifest, name: &str, band: Band) -> bool {
    let Some(task) = manifest.task(name) else {
        return true;
    };
    task.band.is_above(band)
}

/// Writes the constant with the chip layer setting of each line of a shared interrupt controller
/// that the manifest gives to a task, which the kernel passes to the chip layer at reset. A line
/// that the chip layer does not support stops the build (SPH-BLD-021).
fn write_interrupt_lines(manifest: &Manifest, out: &mut String) {
    out.push_str("\n/// The lines of the shared interrupt controllers of the tasks (SPH-BLD-021).\n#[allow(clippy::panic, reason = \"a panic in a constant stops the build\")]\nconst SOPHRON_INTERRUPT_LINES: &[chip::InterruptLine] = &[\n");
    for line in &manifest.lines {
        let _ = writeln!(
            out,
            "    if let Some(line) = chip::interrupt_line(\"{0}\", \"{1}\", {2}, \"{3}\", {4}) {{\n        line\n    }} else {{\n        panic!(\"the chip layer does not support interrupt line `{5}`\")\n    }},",
            line.line.controller,
            line.line.port,
            line.line.pin,
            line.line.edge,
            line.line.irq,
            line.line.name
        );
    }
    out.push_str("];\n");
    for line in &manifest.lines {
        let _ = writeln!(
            out,
            "\n/// The pin of line `{0}` is not a peripheral pin of a task (SPH-BLD-021).\n#[allow(clippy::panic, reason = \"a panic in a constant stops the build\")]\nconst _: () = if chip::is_peripheral_pin(SOPHRON_TASK_PERIPHERALS, \"{1}\", {2}) {{\n    panic!(\"pin {2} of `{1}`, interrupt line `{0}`, is a pin of a peripheral of a task\")\n}};",
            line.line.name, line.line.port, line.line.pin
        );
    }
}

/// Writes one constant for each chip select and each output pin of the system, which stops the
/// kernel build when the pin is also a pin of a peripheral that the manifest gives to a task
/// (SPH-BLD-016, SPH-BLD-058). The chip
/// layer holds the pins of the peripherals, so the check runs where its table is.
fn write_select_checks(manifest: &Manifest, out: &mut String) {
    for device in &manifest.devices.spi {
        let _ = writeln!(
            out,
            "\n/// The chip select of `{0}` is not a peripheral pin of a task (SPH-BLD-016).\n#[allow(clippy::panic, reason = \"a panic in a constant stops the build\")]\nconst _: () = if chip::is_peripheral_pin(SOPHRON_TASK_PERIPHERALS, \"{1}\", {2}) {{\n    panic!(\"pin {2} of `{1}`, the chip select of `{0}`, is a pin of a peripheral of a task\")\n}};",
            device.device.name, device.device.select_port, device.device.select_pin
        );
    }
    for output in &manifest.outputs {
        let _ = writeln!(
            out,
            "\n/// Output pin `{0}` is not a peripheral pin of a task (SPH-BLD-058).\n#[allow(clippy::panic, reason = \"a panic in a constant stops the build\")]\nconst _: () = if chip::is_peripheral_pin(SOPHRON_TASK_PERIPHERALS, \"{1}\", {2}) {{\n    panic!(\"pin {2} of `{1}`, output pin `{0}`, is a pin of a peripheral of a task\")\n}};",
            output.pin.name, output.pin.port, output.pin.pin
        );
    }
}

/// Writes one constant for each pin that the manifest names: each chip select, each interrupt line,
/// each output pin and each card detect switch. The constant stops the kernel build when the pin number is not
/// below the number of pins of its GPIO peripheral, which the chip layer gives (SPH-BLD-033).
fn write_pin_count_checks(manifest: &Manifest, out: &mut String) {
    let mut pins: Vec<(String, String, u32)> = Vec::new();
    for device in &manifest.devices.spi {
        let what = format!("the chip select of `{}`", device.device.name);
        pins.push((
            what,
            device.device.select_port.clone(),
            u32::from(device.device.select_pin),
        ));
    }
    for line in &manifest.lines {
        let what = format!("interrupt line `{}`", line.line.name);
        pins.push((what, line.line.port.clone(), u32::from(line.line.pin)));
    }
    for output in &manifest.outputs {
        let what = format!("output pin `{}`", output.pin.name);
        pins.push((what, output.pin.port.clone(), u32::from(output.pin.pin)));
    }
    for peripheral in &manifest.peripherals {
        if let Some(detect) = &peripheral.card_detect {
            let what = format!("the card detect switch of `{}`", peripheral.name);
            pins.push((what, detect.port.clone(), u32::from(detect.pin)));
        }
    }
    for (what, port, pin) in pins {
        let _ = writeln!(
            out,
            "\n/// Pin {pin} of `{port}`, {what}, is a pin of its bank (SPH-BLD-033).\n#[allow(clippy::panic, reason = \"a panic in a constant stops the build\")]\nconst _: () = if chip::pin_count(\"{port}\") <= {pin} {{\n    panic!(\"pin {pin} of `{port}`, {what}, is not a pin of the bank\")\n}};"
        );
    }
}

/// The start code of a host executable whose tasks are in a `no_std` library.
fn host_start(manifest: &Manifest, table: &[u8]) -> String {
    let mut out = String::new();
    if !manifest.target.host {
        return out;
    }
    out.push_str("// Generated by sophron-build from the system manifest. Do not edit.\n\n");
    write_table_static(&mut out, table);
    write_cells(manifest, &mut out);
    for task in &manifest.tasks {
        write_handle_constructor(manifest, task, &mut out);
    }
    write_host_entries(manifest, &mut out);
    out
}

/// Writes the constructor of the handles of a task, for the handle type of the declarations.
fn write_handle_constructor(manifest: &Manifest, task: &Task, out: &mut String) {
    let type_name = format!("{}Handles", pascal(&task.name));
    let _ = writeln!(
        out,
        "/// Creates the handles of task `{}`. Only the start code calls this (SPH-CELL-004).\npub fn {}_handles() -> {type_name} {{\n    {type_name} {{",
        task.name, task.name
    );
    for (cell, writer) in task_cells(manifest, task) {
        let role = if writer { "writer" } else { "reader" };
        let _ = writeln!(
            out,
            "        {}: SOPHRON_CELL_{}.{role}(),",
            handle_field(cell, writer),
            upper(&cell.name)
        );
    }
    out.push_str("    }\n}\n\n");
}

fn write_table_static(out: &mut String, table: &[u8]) {
    let length = table.len();
    out.push_str("/// The image table (SPH-BLD-007).\n");
    out.push_str("#[used]\n");
    out.push_str("#[unsafe(no_mangle)]\n");
    out.push_str(
        "#[cfg_attr(target_os = \"macos\", unsafe(link_section = \"__DATA,__sophron_tbl\"))]\n",
    );
    out.push_str(
        "#[cfg_attr(not(target_os = \"macos\"), unsafe(link_section = \".sophron.table\"))]\n",
    );
    let _ = write!(out, "pub static SOPHRON_TABLE: [u8; {length}] = [");
    for (index, byte) in table.iter().enumerate() {
        if index % 16 == 0 {
            out.push_str("\n   ");
        }
        let _ = write!(out, " 0x{byte:02x},");
    }
    out.push_str("\n];\n\n");
}

fn write_constants(manifest: &Manifest, out: &mut String) {
    out.push_str("/// The task indices and notification bits of the system.\n");
    out.push_str("pub mod ids {\n");
    for (index, task) in manifest.tasks.iter().enumerate() {
        let _ = writeln!(
            out,
            "    /// Task `{}`.\n    pub const {}: hs_sophron_task::TaskIndex = hs_sophron_task::TaskIndex({index});",
            task.name,
            upper(&task.name)
        );
    }
    let _ = writeln!(
        out,
        "    /// The bit that reports a fault to the supervisor.\n    pub const FAULT_BITS: u32 = 1 << {};",
        manifest.fault_bit
    );
    let _ = writeln!(
        out,
        "    /// The number of tasks.\n    pub const TASK_COUNT: u8 = {};",
        manifest.tasks.len()
    );
    out.push_str("    /// The name of each task index, for a report.\n    pub const TASK_NAMES: [&str; TASK_COUNT as usize] = [");
    for task in &manifest.tasks {
        let _ = write!(out, "\"{}\", ", task.name);
    }
    out.push_str("];\n");
    // The restart policy as in the task record: N, and T in seconds with 0 for an unbounded window
    // (SPH-SUP-003, SPH-SUP-004). Plain arrays keep the declarations free of a supervisor type.
    out.push_str(
        "    /// N of the restart policy of each task index (SPH-SUP-003).\n    pub const RESTART_TIMES: [u8; hs_sophron_task::MAX_TASKS] = [",
    );
    for index in 0..MAX_TASKS {
        let mut times = 0;
        if let Some(task) = manifest.tasks.get(index) {
            times = task.restart_times();
        }
        let _ = write!(out, "{times}, ");
    }
    out.push_str("];\n");
    out.push_str(
        "    /// T of the restart policy of each task index in seconds; 0 is an unbounded window.\n    pub const RESTART_WINDOWS_S: [u32; hs_sophron_task::MAX_TASKS] = [",
    );
    for index in 0..MAX_TASKS {
        let mut seconds = 0;
        if let Some(task) = manifest.tasks.get(index) {
            seconds = task.restart_window_s();
        }
        let _ = write!(out, "{seconds}, ");
    }
    out.push_str("];\n");
    write_watch_constants(manifest, out);
    crate::health::write_constants(manifest, out);
    write_block_constants(manifest, out);
    write_network_constants(manifest, out);
    for irq in &manifest.irqs {
        let _ = writeln!(
            out,
            "    /// Interrupt {}.\n    pub const IRQ_{}: u8 = {};\n    /// The notification bit of interrupt {}.\n    pub const IRQ_{}_BIT: u32 = 1 << {};",
            irq.irq, irq.irq, irq.irq, irq.irq, irq.irq, irq.bit
        );
    }
    out.push_str("}\n\n");
}

/// Writes the network address of the system and its prefix length, for the task that owns `eth`
/// (SPH-BLD-043). A system without a network address gets no constant.
fn write_network_constants(manifest: &Manifest, out: &mut String) {
    let Some(network) = &manifest.network else {
        return;
    };
    let Some(([a, b, c, d], prefix)) = network.parts() else {
        return;
    };
    let _ = writeln!(
        out,
        "    /// The IPv4 address of the system (SPH-BLD-043).\n    pub const NETWORK_ADDRESS: [u8; 4] = [{a}, {b}, {c}, {d}];\n    /// The prefix length of the network of the system (SPH-BLD-043).\n    pub const NETWORK_PREFIX: u8 = {prefix};"
    );
}

/// Writes the watch window of each task in tenths of a second, the safety tasks, and the check-in
/// bit of the watchdog task, for the watchdog task (SPH-BLD-024). A maximum of 0 is a task that the
/// watchdog task does not watch.
fn write_watch_constants(manifest: &Manifest, out: &mut String) {
    let mut minimums = String::new();
    let mut maximums = String::new();
    let mut safety: TaskMask = 0;
    for index in 0..MAX_TASKS {
        let mut window = (0, 0);
        if let Some(task) = manifest.tasks.get(index) {
            window = (
                task.watch_min_ds.unwrap_or(0),
                task.watch_max_ds.unwrap_or(0),
            );
            if task.band == crate::manifest::Band::Safety {
                safety |= bit_of(Some(index));
            }
        }
        let _ = write!(minimums, "{}, ", window.0);
        let _ = write!(maximums, "{}, ", window.1);
    }
    let _ = writeln!(
        out,
        "    /// The opening of the watch window of each task index, in tenths of a second (SPH-BLD-024).\n    pub const WATCH_MIN_DS: [u16; hs_sophron_task::MAX_TASKS] = [{minimums}];\n    /// The closing of the watch window of each task index; 0 for a task that is not watched.\n    pub const WATCH_MAX_DS: [u16; hs_sophron_task::MAX_TASKS] = [{maximums}];\n    /// Bit `n` set: task `n` is a safety task.\n    pub const SAFETY_TASKS: hs_sophron_task::TaskMask = 0b{safety:b};"
    );
    if let Some(bit) = manifest.check_in_bit() {
        let _ = writeln!(
            out,
            "    /// The bit that the supervisor posts to the watchdog task to check in (SPH-BLD-024).\n    pub const WATCHDOG_CHECK_IN_BIT: u32 = 1 << {bit};"
        );
    }
}

fn write_cells(manifest: &Manifest, out: &mut String) {
    for cell in &manifest.cells {
        let _ = writeln!(
            out,
            "/// Cell `{}`: written by `{}`, read by {:?}.\n#[unsafe(no_mangle)]\n#[cfg_attr(target_os = \"none\", unsafe(link_section = \".cell.{}\"))]\npub static SOPHRON_CELL_{}: {} = <{}>::new();\n",
            cell.name,
            cell.writer,
            cell.readers,
            cell.name,
            upper(&cell.name),
            cell_type(cell),
            cell_type(cell)
        );
    }
}

fn write_task_handles(manifest: &Manifest, task: &Task, out: &mut String) {
    let type_name = format!("{}Handles", pascal(&task.name));
    let _ = writeln!(
        out,
        "/// The handles of task `{}`: only the cells it writes or reads (SPH-BLD-006).\npub struct {type_name} {{",
        task.name
    );
    let mut fields = Vec::new();
    for cell in &manifest.cells {
        let writes = cell.writer == task.name;
        let reads = cell.readers.contains(&task.name);
        if writes {
            fields.push((
                format!("{}_writer", cell.name),
                handle_type(cell, true),
                format!("SOPHRON_CELL_{}.writer()", upper(&cell.name)),
            ));
        }
        if reads {
            fields.push((
                format!("{}_reader", cell.name),
                handle_type(cell, false),
                format!("SOPHRON_CELL_{}.reader()", upper(&cell.name)),
            ));
        }
    }
    for (name, kind, _) in &fields {
        let _ = writeln!(out, "    /// Handle `{name}`.\n    pub {name}: {kind},");
    }
    out.push_str("}\n\n");
    let _ = writeln!(
        out,
        "/// Creates the handles of task `{}`. Only the start code calls this (SPH-CELL-004).\npub fn {}_handles() -> {type_name} {{\n    {type_name} {{",
        task.name, task.name
    );
    for (name, _, init) in &fields {
        let _ = writeln!(out, "        {name}: {init},");
    }
    out.push_str("    }\n}\n\n");
}

/// The declarations that each task image includes: identities and handle types, no storage.
fn declarations(manifest: &Manifest) -> String {
    let mut out = String::new();
    out.push_str("// Generated by sophron-build from the system manifest. Do not edit.\n\n");
    write_constants(&manifest.for_core(0), &mut out);
    // The tasks of another core have the indices of its kernel (SPH-MC-002).
    for core in manifest.active_cores() {
        if core == 0 {
            continue;
        }
        let mut constants = String::new();
        write_constants(&manifest.for_core(core), &mut constants);
        let _ = writeln!(
            out,
            "/// The task indices and notification bits of core {core}.\npub mod core{core} {{\n{constants}}}\n"
        );
    }
    for task in &manifest.tasks {
        write_handle_type(manifest, task, &mut out);
        if !manifest.target.host {
            write_peripherals_type(manifest, task, &mut out);
        }
    }
    out
}

/// The cells that a task writes or reads, with the handle field name and the role.
fn task_cells<'manifest>(
    manifest: &'manifest Manifest,
    task: &Task,
) -> Vec<(&'manifest crate::manifest::Cell, bool)> {
    let mut cells = Vec::new();
    for cell in &manifest.cells {
        let writes = cell.writer == task.name;
        let reads = cell.readers.contains(&task.name);
        if writes || reads {
            cells.push((cell, writes));
        }
    }
    cells
}

fn handle_field(cell: &crate::manifest::Cell, writer: bool) -> String {
    let role = if writer { "writer" } else { "reader" };
    format!("{}_{role}", cell.name)
}

/// Writes the handle type of a task, with no constructor.
fn write_handle_type(manifest: &Manifest, task: &Task, out: &mut String) {
    let type_name = format!("{}Handles", pascal(&task.name));
    let _ = writeln!(
        out,
        "/// The handles of task `{}`: only the cells it writes or reads (SPH-BLD-006).\npub struct {type_name} {{",
        task.name
    );
    for (cell, writer) in task_cells(manifest, task) {
        let name = handle_field(cell, writer);
        let kind = handle_type(cell, writer);
        let _ = writeln!(out, "    /// Handle `{name}`.\n    pub {name}: {kind},");
    }
    out.push_str("}\n\n");
}

/// Gives the region of a plan with a label.
#[allow(
    clippy::manual_find,
    reason = "HA-NO-HIDDEN-DECISION: `find` would take a closure that decides"
)]
fn region_labelled<'plan>(regions: &'plan [Region], label: &str) -> Option<&'plan Region> {
    for region in regions {
        if region.label == label {
            return Some(region);
        }
    }
    None
}

/// Builds the inputs of one task image (SPH-BLD-010).
fn task_image(
    manifest: &Manifest,
    task: &Task,
    regions: &[Region],
    plan_regions: &[Vec<Region>],
) -> TaskImage {
    TaskImage {
        name: task.name.clone(),
        core: task.core,
        linker_script: task_linker_script(manifest, task, regions),
        rust: task_start_code(manifest, task, regions, plan_regions),
    }
}

/// @relation(SPH-BLD-055, scope=function)
/// The linker script of a task image. The stack is at the bottom of the data region, so that an
/// overflow leaves the region and faults the task (SPH-ARCH-V7M-008). The data and the zero-initialised
/// data follow the stack.
fn task_linker_script(manifest: &Manifest, task: &Task, regions: &[Region]) -> String {
    let code = region_labelled(regions, &format!("{}.code", task.name));
    let data = region_labelled(regions, &format!("{}.data", task.name));
    let (Some(code), Some(data)) = (code, data) else {
        return String::new();
    };
    let mut out = String::new();
    let _ = writeln!(
        out,
        "/* Generated by sophron-build for task `{}`. Do not edit. */\nMEMORY\n{{\n  CODE : ORIGIN = 0x{:08x}, LENGTH = 0x{:08x}\n  DATA : ORIGIN = 0x{:08x}, LENGTH = 0x{:08x}\n}}\n",
        task.name, code.base, code.size, data.base, data.size
    );
    write_capacities(&mut out, false);
    out.push_str("ENTRY(_sophron_task_start)\n\n");
    out.push_str("/* No segment holds the file header, so that only the code and the data load. */\nPHDRS\n{\n  code PT_LOAD;\n  data PT_LOAD;\n}\n\n");
    let _ = writeln!(
        out,
        "__sophron_stack_top = ORIGIN(DATA) + 0x{:08x};",
        task.stack_bytes
    );
    for (cell, _) in task_cells(manifest, task) {
        let label = format!("cell.{}", cell.name);
        if let Some(region) = region_labelled(regions, &label) {
            let _ = writeln!(out, "__sophron_cell_{} = 0x{:08x};", cell.name, region.base);
        }
    }
    let _ = writeln!(
        out,
        "\nSECTIONS\n{{\n  .text ORIGIN(CODE) : {{ KEEP(*(.sophron.task_start)) *(.text .text.*) . = ALIGN(16); }} > CODE :code\n  .rodata : {{ *(.rodata .rodata.*) . = ALIGN(16); }} > CODE :code\n  .data ORIGIN(DATA) + 0x{:08x} : ALIGN(4) {{ __sophron_data_start = .; *(.data .data.*) . = ALIGN(4); __sophron_data_end = .; }} > DATA AT > CODE :data\n  __sophron_data_load = LOADADDR(.data);\n  .bss (NOLOAD) : ALIGN(4) {{ __sophron_bss_start = .; *(.bss .bss.* COMMON) . = ALIGN(4); __sophron_bss_end = .; }} > DATA :data\n  /DISCARD/ : {{ *(.ARM.exidx .ARM.exidx.*) *(.eh_frame .eh_frame_hdr) }}\n}}\n",
        task.stack_bytes
    );
    out.push_str("ASSERT((_sophron_task_start & ~1) == ORIGIN(CODE), \"the entry point is the base of the code region\");\n");
    out
}

/// The start code of a task image: the entry point at the base of the code region, the cell
/// symbols of the task, the handles, and the panic handler. It meets the binary entry contract for a
/// task in Rust, and calls the entry through the task trait.
/// @relation(SPH-PORT-094, SPH-BLD-047, scope=function)
fn task_start_code(
    manifest: &Manifest,
    task: &Task,
    regions: &[Region],
    plan_regions: &[Vec<Region>],
) -> String {
    let type_name = format!("{}Handles", pascal(&task.name));
    let mut out = String::new();
    let _ = writeln!(
        out,
        "// Generated by sophron-build for task `{}`. Do not edit.\n\nunsafe extern \"C\" {{",
        task.name
    );
    out.push_str("    safe static __sophron_data_start: u32;\n    safe static __sophron_data_end: u32;\n    safe static __sophron_data_load: u32;\n    safe static __sophron_bss_start: u32;\n    safe static __sophron_bss_end: u32;\n");
    for (cell, _) in task_cells(manifest, task) {
        let _ = writeln!(
            out,
            "    safe static __sophron_cell_{}: {};",
            cell.name,
            cell_type(cell)
        );
    }
    out.push_str("}\n\n");
    let _ = writeln!(
        out,
        "/// Creates the handles of task `{}` (SPH-CELL-004).\nfn handles() -> {type_name} {{\n    {type_name} {{",
        task.name
    );
    for (cell, writer) in task_cells(manifest, task) {
        let role = if writer { "writer" } else { "reader" };
        let _ = writeln!(
            out,
            "        {}: __sophron_cell_{}.{role}(),",
            handle_field(cell, writer),
            cell.name
        );
    }
    out.push_str("    }\n}\n\n");
    write_peripherals_constructor(manifest, task, regions, plan_regions, &mut out);
    let peripherals_type = format!("{}Peripherals", pascal(&task.name));
    let _ = writeln!(
        out,
        "/// The entry point of the task image, at the base of its code region (SPH-BLD-010).\n#[unsafe(no_mangle)]\n#[unsafe(link_section = \".sophron.task_start\")]\npub extern \"C\" fn _sophron_task_start(start_word: u32) -> ! {{\n    let memory = hs_sophron_task_rt::Memory {{\n        data: hs_sophron_task_rt::Section {{\n            start: (&raw const __sophron_data_start).cast_mut(),\n            end: (&raw const __sophron_data_end).cast_mut(),\n            load: &raw const __sophron_data_load,\n        }},\n        bss: hs_sophron_task_rt::Section {{\n            start: (&raw const __sophron_bss_start).cast_mut(),\n            end: (&raw const __sophron_bss_end).cast_mut(),\n            load: core::ptr::null(),\n        }},\n    }};\n    hs_sophron_task_rt::start(&memory, start_word, task_main, 1 << {}, task_handles)\n}}\n\n/// Runs the entry function of the task. It is a function of its own in the image, so that a debugger can stop at it.\n#[inline(never)]\nfn task_main(\n    sys: &hs_sophron_task_rt::SvcSys,\n    start: hs_sophron_task::Start,\n    timer: hs_sophron_task::Timer<hs_sophron_task_rt::SvcSys>,\n    handles: hs_sophron_task_rt::TaskHandles<{}, {}>,\n) {{\n    <{} as hs_sophron_task::Task>::run(sys, start, timer, handles);\n}}\n\n/// The handles of the task, for its entry function (SPH-PORT-041).\nfn task_handles() -> hs_sophron_task_rt::TaskHandles<{}, {}> {{\n    hs_sophron_task_rt::TaskHandles {{\n        cells: handles(),\n        peripherals: peripherals(),\n    }}\n}}\n",
        manifest.timer_bit(task).unwrap_or(0),
        type_name,
        peripherals_type,
        task.entry,
        type_name,
        peripherals_type
    );
    out.push_str("/// A panic of the task makes the panic system call (SPH-TGT-010).\n#[panic_handler]\nfn on_panic(_info: &core::panic::PanicInfo<'_>) -> ! {\n    hs_sophron_task_rt::abort()\n}\n");
    out
}

/// The peripherals that the manifest gives a task, in manifest order.
fn owned_peripherals<'manifest>(
    manifest: &'manifest Manifest,
    task: &Task,
) -> Vec<&'manifest crate::manifest::Peripheral> {
    let mut owned = Vec::new();
    for peripheral in &manifest.peripherals {
        if peripheral.owner == task.name {
            owned.push(peripheral);
        }
    }
    owned
}

/// Writes the field of each peripheral of a task, and the VBUS sensing of a USB peripheral
/// (SPH-PORT-041, SPH-BLD-022).
fn write_peripheral_fields(manifest: &Manifest, task: &Task, out: &mut String) {
    for peripheral in owned_peripherals(manifest, task) {
        let _ = writeln!(
            out,
            "    /// Peripheral `{}`.\n    pub {}: hs_sophron_task_rt::Region,",
            peripheral.name, peripheral.name
        );
        if peripheral.vbus_detect.is_some() {
            let _ = writeln!(
                out,
                "    /// True when the board connects VBUS to the sensing input of `{0}` (SPH-BLD-022).\n    pub {0}_vbus_detect: bool,",
                peripheral.name
            );
        }
        if peripheral.card_detect.is_some() {
            let _ = writeln!(
                out,
                "    /// The port of the card detect switch of `{0}`, read only, and its pin (SPH-BLD-025).\n    pub {0}_card_detect: (hs_sophron_task_rt::Region, u32),",
                peripheral.name
            );
        }
        if peripheral.link.is_some() {
            let _ = writeln!(
                out,
                "    /// The speed of the link of `{0}` in Mbit/s, from the board (SPH-BLD-045).\n    pub {0}_link_speed_mbps: u32,\n    /// True when the link of `{0}` is full duplex, from the board (SPH-BLD-045).\n    pub {0}_link_full_duplex: bool,",
                peripheral.name
            );
        }
        if peripheral.irq.is_some() {
            let _ = writeln!(
                out,
                "    /// The polling period of `{0}` in microseconds, or `None` when the task waits on its\n    /// interrupt (SPH-BLD-028).\n    pub {0}_poll_us: Option<u32>,\n    /// The interrupt of `{0}` and its notification bit, when the manifest gives it to the task\n    /// (SPH-BLD-028).\n    pub {0}_irq: Option<(u8, u32)>,",
                peripheral.name
            );
        }
    }
}

/// Writes the peripheral handle type of a task into the declarations: one
/// `hs_sophron_task_rt::Region` field for each peripheral that the manifest gives the task
/// (SPH-PORT-041). The type holds no address; only the start code creates it.
fn write_peripherals_type(manifest: &Manifest, task: &Task, out: &mut String) {
    let _ = writeln!(
        out,
        "/// The handles of the peripherals of task `{}` (SPH-PORT-041).\npub struct {}Peripherals {{",
        task.name,
        pascal(&task.name)
    );
    write_peripheral_fields(manifest, task, out);
    for device in manifest.devices.spi_of(task) {
        let _ = writeln!(
            out,
            "    /// Device `{}` on `{}` (SPH-BLD-015).\n    pub {}: hs_sophron_task::SpiDeviceHandle,",
            device.device.name, device.device.bus, device.device.name
        );
    }
    for device in manifest.devices.i2c_of(task) {
        let _ = writeln!(
            out,
            "    /// Device `{}` on `{}` (SPH-BLD-015).\n    pub {}: hs_sophron_task::I2cDeviceHandle,",
            device.device.name, device.device.bus, device.device.name
        );
    }
    write_output_pin_fields(manifest, task, out);
    let grants = manifest
        .devices
        .selects_of(task)
        .len()
        .saturating_add(outputs_of(manifest, task).len());
    if grants != 0 {
        let _ = writeln!(
            out,
            "    /// The output pins that this GPIO driver task drives: the chip selects of its clients\n    /// (SPH-BLD-015) and the output pins of the board (SPH-BLD-058).\n    pub grants: [hs_sophron_task::PinGrant; {grants}],"
        );
    }
    for buffer in &manifest.dma_buffers {
        if buffer.owner == task.name {
            let _ = writeln!(
                out,
                "    /// DMA buffer `{}` for `{}` (SPH-BLD-018).\n    pub {}: hs_sophron_task_rt::DmaBuffer,",
                buffer.name, buffer.master, buffer.name
            );
        }
    }
    let grants = dma_grants_of(manifest, task);
    if !grants.is_empty() {
        let _ = writeln!(
            out,
            "    /// The DMA buffers of the clients of this DMA task (SPH-BLD-019).\n    pub dma_grants: [hs_sophron_task::DmaGrant; {}],",
            grants.len()
        );
    }
    write_block_fields(manifest, task, out);
    if manifest.monitor.as_ref() == Some(&task.name) {
        out.push_str("    /// The status block of the system monitor, read only (SPH-DBG-061).\n    pub status: hs_sophron_monitor::StatusReader,\n");
    }
    out.push_str("}\n\n");
}

/// Writes the fields of the block buffers that a task shares, and, for a block driver task, the
/// table of its clients and of the buffers of its clients (SPH-BLD-029, SPH-BLD-030).
fn write_block_fields(manifest: &Manifest, task: &Task, out: &mut String) {
    for buffer in &manifest.block_buffers {
        let shares = buffer.client == task.name || buffer.driver == task.name;
        if shares {
            let _ = writeln!(
                out,
                "    /// Block buffer `{}` between `{}` and `{}` (SPH-BLD-030).\n    pub {}: hs_sophron_task_rt::DmaBuffer,",
                buffer.name, buffer.client, buffer.driver, buffer.name
            );
        }
    }
}

/// The clients of a block driver task (SPH-BLD-029).
fn block_clients_of<'manifest>(
    manifest: &'manifest Manifest,
    task: &Task,
) -> Vec<&'manifest crate::manifest::BlockClient> {
    let mut found = Vec::new();
    for entry in &manifest.block_clients {
        if entry.driver == task.name {
            found.push(entry);
        }
    }
    found
}

/// The block buffers of the clients of a block driver task, with the index of each buffer
/// (SPH-BLD-030).
fn block_grants_of<'manifest>(
    manifest: &'manifest Manifest,
    task: &Task,
) -> Vec<(usize, &'manifest crate::manifest::BlockBuffer)> {
    let mut found = Vec::new();
    for (index, buffer) in manifest.block_buffers.iter().enumerate() {
        if buffer.driver == task.name {
            found.push((index, buffer));
        }
    }
    found
}

/// Writes the start-code values of the block buffers, the clients and the buffer grants of a task
/// (SPH-BLD-029, SPH-BLD-030).
fn write_block_values(manifest: &Manifest, task: &Task, regions: &[Region], out: &mut String) {
    for (index, buffer) in manifest.block_buffers.iter().enumerate() {
        let shares = buffer.client == task.name || buffer.driver == task.name;
        let region = region_labelled(regions, &format!("block.{}", buffer.name));
        if let (true, Some(region)) = (shares, region) {
            let _ = writeln!(
                out,
                "        {}: hs_sophron_task_rt::DmaBuffer::from_start_code(0x{:08x}, 0x{:x}, {index}),",
                buffer.name, region.base, region.size
            );
        }
    }
}

/// Writes, for each block driver task, the constant table of its clients and of the block buffers
/// of its clients (SPH-BLD-029, SPH-BLD-030). The tables hold no address, so they are constants of
/// the declarations, which the host port also includes.
fn write_block_constants(manifest: &Manifest, out: &mut String) {
    for task in &manifest.tasks {
        let clients = block_clients_of(manifest, task);
        if clients.is_empty() {
            continue;
        }
        let _ = writeln!(
            out,
            "    /// The clients of block driver task `{}` (SPH-BLD-029).\n    pub const BLOCK_CLIENTS_{}: [hs_sophron_task::BlockClient; {}] = [",
            task.name,
            upper(&task.name),
            clients.len()
        );
        for entry in clients {
            let client = manifest.task_index(&entry.client).unwrap_or(0);
            let mut priority = u8::MAX;
            if let Some(found) = manifest.task(&entry.client) {
                priority = found.priority;
            }
            let _ = writeln!(
                out,
                "        hs_sophron_task::BlockClient {{ client: hs_sophron_task::TaskIndex({client}), first_block: {}, blocks: {}, priority: {priority} }},",
                entry.first_block, entry.blocks
            );
        }
        out.push_str("    ];\n");
        let grants = block_grants_of(manifest, task);
        let _ = writeln!(
            out,
            "    /// The block buffers of the clients of block driver task `{}` (SPH-BLD-030).\n    pub const BLOCK_BUFFERS_{}: [hs_sophron_task::BlockBufferGrant; {}] = [",
            task.name,
            upper(&task.name),
            grants.len()
        );
        for (index, buffer) in grants {
            let client = manifest.task_index(&buffer.client).unwrap_or(0);
            let _ = writeln!(
                out,
                "        hs_sophron_task::BlockBufferGrant {{ index: {index}, client: hs_sophron_task::TaskIndex({client}), blocks: {} }},",
                buffer.blocks
            );
        }
        out.push_str("    ];\n");
    }
    for (index, buffer) in manifest.block_buffers.iter().enumerate() {
        let _ = writeln!(
            out,
            "    /// The index of block buffer `{}` (SPH-BLD-030).\n    pub const BLOCK_BUFFER_{}: u8 = {index};",
            buffer.name,
            upper(&buffer.name)
        );
    }
}

/// The DMA buffers that a task serves as the owner of a DMA engine: each buffer of the manifest whose
/// bus master is an engine that the task owns, with the index of the buffer (SPH-BLD-019).
fn dma_grants_of<'manifest>(
    manifest: &'manifest Manifest,
    task: &Task,
) -> Vec<(usize, &'manifest crate::manifest::DmaBuffer)> {
    let mut grants = Vec::new();
    for (index, buffer) in manifest.dma_buffers.iter().enumerate() {
        let mut served = false;
        for peripheral in &manifest.peripherals {
            let engine = peripheral.bus_master.as_deref() == Some("engine");
            let owned = peripheral.owner == task.name;
            served = served || (engine && owned && peripheral.name == buffer.master);
        }
        if served {
            grants.push((index, buffer));
        }
    }
    grants
}

/// Writes the function of the start code that creates the peripheral handles of a task, from the
/// base and the size of the board declarations. Task code then holds no address and no `unsafe`
/// code for its peripherals (SPH-PORT-041, SPH-PORT-042). A task that owns no peripheral gets an
/// empty handle type (SPH-BLD-013).
fn write_peripherals_constructor(
    manifest: &Manifest,
    task: &Task,
    regions: &[Region],
    plan_regions: &[Vec<Region>],
    out: &mut String,
) {
    let type_name = format!("{}Peripherals", pascal(&task.name));
    let _ = writeln!(
        out,
        "/// Creates the peripheral handles. Only the start code calls this (SPH-PORT-042).\nfn peripherals() -> {type_name} {{\n    {type_name} {{"
    );
    for peripheral in owned_peripherals(manifest, task) {
        let _ = writeln!(
            out,
            "        {}: hs_sophron_task_rt::Region::from_start_code(0x{:08x}, 0x{:x}),",
            peripheral.name, peripheral.base, peripheral.size
        );
        if let Some(detect) = peripheral.vbus_detect {
            let _ = writeln!(out, "        {}_vbus_detect: {detect},", peripheral.name);
        }
        if let Some(detect) = &peripheral.card_detect {
            let _ = writeln!(
                out,
                "        {}_card_detect: (hs_sophron_task_rt::Region::from_start_code(0x{:08x}, 0x{:x}), {}),",
                peripheral.name, detect.base, detect.size, detect.pin
            );
        }
        if let Some(link) = peripheral.link {
            let _ = writeln!(
                out,
                "        {0}_link_speed_mbps: {1},\n        {0}_link_full_duplex: {2},",
                peripheral.name, link.speed_mbps, link.full_duplex
            );
        }
        write_wake_values(manifest, task, peripheral, out);
    }
    write_device_handles(manifest, task, out);
    for buffer in &manifest.dma_buffers {
        if buffer.owner != task.name {
            continue;
        }
        if let Some(region) = region_labelled(regions, &format!("dma.{}", buffer.name)) {
            let index = buffer_index(manifest, &buffer.name);
            let _ = writeln!(
                out,
                "        {}: hs_sophron_task_rt::DmaBuffer::from_start_code(0x{:08x}, 0x{:x}, {index}),",
                buffer.name, region.base, region.size
            );
        }
    }
    write_dma_grants(manifest, task, plan_regions, out);
    write_block_values(manifest, task, regions, out);
    let monitor = manifest.monitor.as_ref() == Some(&task.name);
    let status = region_labelled(regions, crate::regions::MONITOR_STATUS);
    if let (true, Some(status)) = (monitor, status) {
        let _ = writeln!(
            out,
            "        status: hs_sophron_monitor::StatusReader::from_start_code(0x{:08x}, 0x{:x}),",
            status.base, status.size
        );
    }
    out.push_str("    }\n}\n\n");
}

fn buffer_index(manifest: &Manifest, name: &str) -> usize {
    for (index, buffer) in manifest.dma_buffers.iter().enumerate() {
        if buffer.name == name {
            return index;
        }
    }
    0
}

/// Writes the table of the DMA buffers of the clients, for the start code of the owner of a DMA
/// engine (SPH-BLD-019).
fn write_dma_grants(
    manifest: &Manifest,
    task: &Task,
    plan_regions: &[Vec<Region>],
    out: &mut String,
) {
    let grants = dma_grants_of(manifest, task);
    if grants.is_empty() {
        return;
    }
    out.push_str("        dma_grants: [\n");
    for (index, buffer) in grants {
        let client = manifest.task_index(&buffer.owner).unwrap_or(0);
        let label = format!("dma.{}", buffer.name);
        let mut base = 0;
        let mut size = 0;
        if let Some(regions) = plan_regions.get(client) {
            if let Some(region) = region_labelled(regions, &label) {
                base = region.base;
                size = region.size;
            }
        }
        let _ = writeln!(
            out,
            "            hs_sophron_task::DmaGrant {{ index: {index}, client: hs_sophron_task::TaskIndex({client}), base: 0x{base:08x}, size: 0x{size:x} }},"
        );
    }
    out.push_str("        ],\n");
}

/// Writes the device handles of the owner of a bus, and the pin grants of the owner of a
/// chip-select port, from the board declaration (SPH-BLD-015).
fn write_device_handles(manifest: &Manifest, task: &Task, out: &mut String) {
    for device in manifest.devices.spi_of(task) {
        let driver = manifest.task_index(&device.select_driver).unwrap_or(0);
        let _ = writeln!(
            out,
            "        {}: hs_sophron_task::SpiDeviceHandle::from_start_code(hs_sophron_task::TaskIndex({driver}), {}, {}, {}, {}),",
            device.device.name,
            device.select_port_index,
            device.device.select_pin,
            device.device.mode,
            device.device.max_hz
        );
    }
    for device in manifest.devices.i2c_of(task) {
        let _ = writeln!(
            out,
            "        {}: hs_sophron_task::I2cDeviceHandle::from_start_code(0x{:02x}),",
            device.device.name, device.device.address
        );
    }
    write_output_pin_handles(manifest, task, out);
    let selects = manifest.devices.selects_of(task);
    let outputs = outputs_of(manifest, task);
    if selects.is_empty() && outputs.is_empty() {
        return;
    }
    out.push_str("        grants: [\n");
    for output in outputs {
        write_output_grant(manifest, output, out);
    }
    for device in selects {
        let client = manifest.task_index(&device.owner).unwrap_or(0);
        let _ = writeln!(
            out,
            "            hs_sophron_task::PinGrant {{ port: {}, pin: {}, client: Some(hs_sophron_task::TaskIndex({client})), initial_high: true, output: hs_sophron_task::OutputType::PushPull }},",
            device.select_port_index, device.device.select_pin
        );
    }
    out.push_str("        ],\n");
}

fn write_host_entries(manifest: &Manifest, out: &mut String) {
    let is_host = manifest.target.host;
    if !is_host {
        return;
    }
    for task in &manifest.tasks {
        let _ = writeln!(
            out,
            "/// Starts task `{0}` on the host, with its start kind and its timer handle (SPH-PORT-013,\n/// SPH-PORT-017, SPH-BLD-017).\nfn start_{0}(sys: &hs_sophron_host::HostSys, start: hs_sophron_task::Start) {{\n    let timer = hs_sophron_task::Timer::from_start_code(sys.clone(), 1 << {2});\n    <{1} as hs_sophron_task::Task>::run(sys, start, timer, {0}_handles());\n}}\n",
            task.name,
            task.entry,
            manifest.timer_bit(task).unwrap_or(0)
        );
    }
    out.push_str("/// The entry of each task, in task order, for the host port.\npub fn host_entries() -> Vec<hs_sophron_host::TaskEntry> {\n    vec![");
    for task in &manifest.tasks {
        let _ = write!(out, "start_{}, ", task.name);
    }
    out.push_str("]\n}\n");
}

fn linker_script(manifest: &Manifest, plan: &Plan) -> String {
    let mut out = String::new();
    out.push_str("/* Generated by sophron-build from the system manifest. Do not edit. */\n");
    out.push_str(
        "/* The including script defines the memory region SOPHRON_TABLE_MEMORY, for example */\n",
    );
    out.push_str(
        "/* with REGION_ALIAS(\"SOPHRON_TABLE_MEMORY\", FLASH), before it includes this file. */\n",
    );
    write_capacities(&mut out, true);
    let target = &manifest.target;
    let _ = writeln!(
        out,
        "MEMORY\n{{\n  TASK_FLASH : ORIGIN = 0x{:08x}, LENGTH = 0x{:08x}\n  TASK_RAM   : ORIGIN = 0x{:08x}, LENGTH = 0x{:08x}\n}}\n",
        target.flash_base, target.flash_size, target.ram_base, target.ram_size
    );
    out.push_str(
        "SECTIONS\n{\n  .sophron.table : { KEEP(*(.sophron.table)) } > SOPHRON_TABLE_MEMORY\n",
    );
    let mut seen = std::collections::BTreeSet::new();
    for regions in &plan.tasks {
        for region in regions {
            let device = region.label.starts_with("peripheral.");
            let fresh = seen.insert(region.label.clone());
            if device || !fresh {
                continue;
            }
            let code = region.label.ends_with(".code");
            let memory = if code { "TASK_FLASH" } else { "TASK_RAM" };
            let _ = writeln!(
                out,
                "  .{} 0x{:08x} (NOLOAD) : {{ KEEP(*(.{})) . = 0x{:08x}; }} > {memory}",
                region.label,
                region.base,
                region.label,
                region.base.saturating_add(region.size)
            );
        }
    }
    out.push_str("}\n");
    out
}

/// @relation(SPH-KRN-088, scope=function)
/// Writes the capacities of the build as absolute symbols of an executable (SPH-KRN-088): both
/// capacities for a kernel executable, and the task capacity for a task executable.
fn write_capacities(out: &mut String, kernel: bool) {
    let _ = writeln!(out, "{TASK_CAPACITY_SYMBOL} = {TASK_CAPACITY};");
    if kernel {
        let _ = writeln!(out, "{INTERRUPT_CAPACITY_SYMBOL} = {INTERRUPT_CAPACITY};");
    }
    out.push('\n');
}

/// The absolute symbol of an executable that records the task capacity of its build (SPH-KRN-088).
pub const TASK_CAPACITY_SYMBOL: &str = "__sophron_task_capacity";
/// The absolute symbol of a kernel executable that records the interrupt capacity of its build
/// (SPH-KRN-088).
pub const INTERRUPT_CAPACITY_SYMBOL: &str = "__sophron_interrupt_capacity";

/// The linker script of the kernel executable of a board: the vector table at the base of the
/// kernel code, the image table, the kernel data, the idle stack, and the main stack at the top of
/// the kernel data (SPH-PORT-024).
/// Gives the status block of the system monitor in the plan, or `None` for a system without a
/// monitor (SPH-DBG-061).
fn monitor_status(plan: &Plan) -> Option<&Region> {
    for regions in &plan.tasks {
        if let Some(region) = region_labelled(regions, crate::regions::MONITOR_STATUS) {
            return Some(region);
        }
    }
    None
}

/// @relation(SPH-BLD-055, scope=function)
/// The linker script of the kernel of `core`.
fn kernel_linker_script(
    board: &crate::manifest::KernelBoard,
    core: u8,
    code: crate::board::Area,
    data: crate::board::Area,
    status: Option<&Region>,
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "/* Generated by sophron-build for core {core} of board `{}`. Do not edit. */\nMEMORY\n{{\n  FLASH : ORIGIN = 0x{:08x}, LENGTH = 0x{:08x}\n  RAM   : ORIGIN = 0x{:08x}, LENGTH = 0x{:08x}\n}}\n",
        board.name, code.base, code.size, data.base, data.size
    );
    out.push_str(
        "ENTRY(sophron_reset);\n\n__sophron_main_stack_top = ORIGIN(RAM) + LENGTH(RAM);\n\n",
    );
    write_capacities(&mut out, true);
    if let Some(status) = status {
        // The kernel writes the status block of the system monitor in task RAM (SPH-DBG-061).
        let _ = writeln!(
            out,
            "__sophron_monitor_status = 0x{:08x};\n__sophron_monitor_status_size = 0x{:x};\n",
            status.base, status.size
        );
    }
    out.push_str("SECTIONS\n{\n");
    let boot_block_first = core == 0 && board.boot_block_first;
    if boot_block_first {
        write_boot_block_first(&mut out);
    } else {
        // The image metadata record is at a fixed offset from the start of the image
        // (SPH-LIB-IMG-007). The vector table fills up to it (SPH-BLD-055).
        let _ = writeln!(
            out,
            "  .vectors ORIGIN(FLASH) : {{ LONG(__sophron_main_stack_top); KEEP(*(.sophron.vectors)) . = ORIGIN(FLASH) + 0x{META_OFFSET:x}; }} > FLASH"
        );
        let _ = writeln!(
            out,
            "  .sophron.meta ORIGIN(FLASH) + 0x{META_OFFSET:x} : {{ KEEP(*(.sophron.meta)) . = ALIGN(16); }} > FLASH"
        );
        // The boot block of the chip, when it has one, follows the metadata record (SPH-BLD-032).
        out.push_str(
            "  .sophron.boot_block : { KEEP(*(.sophron.boot_block)) . = ALIGN(16); } > FLASH\n",
        );
    }
    // The chip layer gives the boot ROM the address of the vector table, and it depends on no
    // architecture layer, so it reads the address from this symbol (SPH-BLD-040).
    out.push_str("  __sophron_vectors = ADDR(.vectors);\n");
    // The boot ROM looks for the boot block of core 0 only; it starts another core at an entry that
    // core 0 gives it (SPH-CHIP-RP2350-014).
    let boot_area = if core == 0 { board.boot_area } else { None };
    if let Some(area) = boot_area {
        let _ = writeln!(
            out,
            "  ASSERT(ADDR(.sophron.boot_block) + SIZEOF(.sophron.boot_block) <= ORIGIN(FLASH) + 0x{area:x}, \"the boot block of the chip is outside its boot area (SPH-BLD-032)\")"
        );
    }
    // Each output section of flash ends on 16 bytes, the largest alignment of the next section, so
    // that the linker writes the padding into the section and no byte of flash is in no section
    // (SPH-BLD-055). The image table is the last content of flash: it holds the CRC of each byte
    // before it (SPH-BLD-049).
    out.push_str("  .text : { *(.text .text.*) . = ALIGN(16); } > FLASH\n");
    out.push_str("  .rodata : { *(.rodata .rodata.*) . = ALIGN(16); } > FLASH\n");
    out.push_str("  .sophron.dma : ALIGN(4) { KEEP(*(.sophron.dma)) . = ALIGN(16); } > FLASH\n");
    out.push_str("  .data : ALIGN(4) { __sophron_kernel_data_start = .; *(.data .data.*) . = ALIGN(4); __sophron_kernel_data_end = .; } > RAM AT > FLASH\n");
    out.push_str("  __sophron_kernel_data_load = LOADADDR(.data);\n");
    out.push_str("  .sophron.table : { KEEP(*(.sophron.table)) } > FLASH\n");
    out.push_str("  .bss (NOLOAD) : ALIGN(4) { __sophron_kernel_bss_start = .; *(.bss .bss.* COMMON) . = ALIGN(4); __sophron_kernel_bss_end = .; } > RAM\n");
    out.push_str(
        "  .idle_stack (NOLOAD) : ALIGN(8) { . += 1024; __sophron_idle_stack_top = .; } > RAM\n",
    );
    out.push_str("  /DISCARD/ : { *(.ARM.exidx .ARM.exidx.*) *(.eh_frame .eh_frame_hdr) }\n}\n");
    out
}

/// The region report, and the owner of each peripheral that holds a bus master (SPH-BLD-020).
fn region_report(manifest: &Manifest, plan: &Plan) -> String {
    let mut out = String::from("task\tregion\tbase\tsize\tattributes\n");
    for (task, regions) in manifest.tasks.iter().zip(plan.tasks.iter()) {
        for region in regions {
            let _ = writeln!(
                out,
                "{}\t{}\t0x{:08x}\t{}\t0x{:x}",
                task.name, region.label, region.base, region.size, region.attributes
            );
        }
    }
    out.push_str("\nbus master\towner\tkind\n");
    for peripheral in &manifest.peripherals {
        if let Some(kind) = &peripheral.bus_master {
            let _ = writeln!(out, "{}\t{}\t{kind}", peripheral.name, peripheral.owner);
        }
    }
    out
}

/// The output pins of the board whose port `task` owns, in the order of the board declaration
/// (SPH-BLD-058).
fn outputs_of<'manifest>(
    manifest: &'manifest Manifest,
    task: &Task,
) -> Vec<&'manifest SystemOutputPin> {
    let mut found = Vec::new();
    for output in &manifest.outputs {
        if output.driver == task.name {
            found.push(output);
        }
    }
    found
}

/// The output pins of the board that `task` drives as a client (SPH-BLD-058).
fn clients_of<'manifest>(
    manifest: &'manifest Manifest,
    task: &Task,
) -> Vec<&'manifest SystemOutputPin> {
    let mut found = Vec::new();
    for output in &manifest.outputs {
        if output.client.as_deref() == Some(task.name.as_str()) {
            found.push(output);
        }
    }
    found
}

/// Writes the handle field of each output pin that `task` drives as a client (SPH-BLD-058).
fn write_output_pin_fields(manifest: &Manifest, task: &Task, out: &mut String) {
    for output in clients_of(manifest, task) {
        let _ = writeln!(
            out,
            "    /// Output pin `{}` on `{}` (SPH-BLD-058).\n    pub {}: hs_sophron_task::OutputPinHandle,",
            output.pin.name, output.pin.port, output.pin.name
        );
    }
}

/// Writes the start-code value of the handle of each output pin that `task` drives as a client
/// (SPH-BLD-058).
fn write_output_pin_handles(manifest: &Manifest, task: &Task, out: &mut String) {
    for output in clients_of(manifest, task) {
        let driver = manifest.task_index(&output.driver).unwrap_or(0);
        let _ = writeln!(
            out,
            "        {}: hs_sophron_task::OutputPinHandle::from_start_code(hs_sophron_task::TaskIndex({driver}), {}, {}),",
            output.pin.name, output.port_index, output.pin.pin
        );
    }
}

/// Writes the grant of an output pin of the board for the task that owns its port (SPH-BLD-058).
fn write_output_grant(manifest: &Manifest, output: &SystemOutputPin, out: &mut String) {
    let mut client = String::from("None");
    if let Some(name) = &output.client {
        client = format!(
            "Some(hs_sophron_task::TaskIndex({}))",
            manifest.task_index(name).unwrap_or(0)
        );
    }
    let kind = if output.pin.output == "open-drain" {
        "OpenDrain"
    } else {
        "PushPull"
    };
    let _ = writeln!(
        out,
        "            hs_sophron_task::PinGrant {{ port: {}, pin: {}, client: {client}, initial_high: {}, output: hs_sophron_task::OutputType::{kind} }},",
        output.port_index,
        output.pin.pin,
        output.pin.level == "high"
    );
}
