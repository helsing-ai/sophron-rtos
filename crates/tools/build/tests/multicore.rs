// @relation(SPH-MC-002, SPH-MC-003, SPH-MC-004, SPH-MC-006, SPH-MC-010, SPH-MC-011, SPH-MC-040, SPH-MC-043, SPH-BLD-035, SPH-PORT-066, SPH-PORT-067, SPH-PORT-068, SPH-BLD-057, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the build tool for a system of two cores.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_build::{Catalogue, Manifest, generate, parse_board, parse_family, plan};
use hs_sophron_table::{REGION_DEVICE, Table};

const MANIFEST: &str = include_str!("manifests/multicore.toml");
const FAMILY: &str = include_str!("manifests/boards/test-mc/test-mc.toml");
const BOARD: &str = include_str!("manifests/boards/test-mc/test-mc-board.toml");

fn catalogue_of(family: &str, board: &str) -> Catalogue {
    Catalogue {
        family_name: String::from("test-mc"),
        family: parse_family(family).expect("test family"),
        boards: vec![(
            String::from("test-mc-board"),
            parse_board(board, "test-mc").expect("test board"),
        )],
    }
}

fn parse(text: &str) -> Result<Manifest, Vec<String>> {
    Manifest::parse(text, &catalogue_of(FAMILY, BOARD))
        .map_err(|errors| errors.iter().map(ToString::to_string).collect())
}

fn with(old: &str, new: &str) -> String {
    assert!(MANIFEST.contains(old), "fixture holds {old:?}");
    MANIFEST.replacen(old, new, 1)
}

fn refused(text: &str, message: &str) {
    let errors = parse(text).expect_err("the manifest is refused");
    assert!(
        errors.iter().any(|error| error.contains(message)),
        "{message}: {errors:?}"
    );
}

/// @relation(SPH-MC-002, SPH-MC-043, scope=function, role=Verifies)
#[test]
fn a_system_of_two_cores_parses() {
    let manifest = parse(MANIFEST).expect("valid manifest");
    assert_eq!(manifest.target.core_count(), 2);
    assert_eq!(manifest.for_core(0).tasks.len(), 2);
    assert_eq!(manifest.for_core(1).tasks.len(), 2);
    assert_eq!(manifest.supervisor_of(1), Some("warden"));
}

/// @relation(SPH-MC-043, SPH-MC-013, scope=function, role=Verifies)
#[test]
fn data_goes_to_the_area_of_its_core_and_a_cell_of_two_cores_to_the_shared_area() {
    let manifest = parse(MANIFEST).expect("valid manifest");
    let planned = plan(&manifest).expect("plan");
    let region = |task: &str, label: &str| {
        let index = manifest.task_index(task).unwrap();
        planned.tasks[index]
            .iter()
            .find(|region| region.label == label)
            .unwrap_or_else(|| panic!("{task} holds {label}"))
            .clone()
    };
    let core0 = 0x2001_0000..0x2004_0000;
    let core1 = 0x2005_0000..0x2008_0000;
    let shared = 0x2008_0000..0x2008_1000;
    assert!(core0.contains(&region("server", "server.data").base));
    assert!(core1.contains(&region("compute", "compute.data").base));
    assert!(shared.contains(&region("server", "cell.results").base));
    assert!(core1.contains(&region("compute", "cell.local").base));
}

/// @relation(SPH-MC-006, SPH-MC-040, scope=function, role=Verifies)
#[test]
fn each_core_gets_its_own_table_part_and_kernel_image() {
    let manifest = parse(MANIFEST).expect("valid manifest");
    let outputs = generate(&manifest).expect("outputs");
    let first = Table::parse(&outputs.table).expect("table of core 0");
    assert_eq!(first.header().core, 0);
    assert_eq!(first.header().task_count, 2);
    let core = outputs.cores.first().expect("outputs of core 1");
    let second = Table::parse(&core.table).expect("table of core 1");
    assert_eq!(second.header().core, 1);
    assert_eq!(second.header().task_count, 2);
    assert_eq!(second.header().supervisor, 0, "warden is task 0 of core 1");
    assert!(core.rust.contains("pub static SOPHRON_TABLE:"));
    assert!(outputs.declarations.contains("pub mod core1"));
}

/// @relation(SPH-MC-040, scope=function, role=Verifies)
#[test]
fn the_kernel_of_core_1_links_into_the_kernel_areas_of_core_1() {
    let manifest = parse(MANIFEST).expect("valid manifest");
    let outputs = generate(&manifest).expect("outputs");
    let binaries: Vec<String> = outputs
        .kernels
        .iter()
        .map(|kernel| kernel.binary())
        .collect();
    assert_eq!(
        binaries,
        ["kernel-test-mc-board", "kernel-test-mc-board-core1"]
    );
    let script = &outputs.kernels[1].linker_script;
    assert!(script.contains("ORIGIN = 0x10020000"), "{script}");
    assert!(script.contains("ORIGIN = 0x20040000"), "{script}");
    assert!(!outputs.kernels[1].linker_script.contains("boot area"));
    let first = &outputs.kernels[0].board_source;
    assert!(
        first.contains("SOPHRON_CORE_VECTORS: &[(u8, u32)] = &[(1, 0x10020000), ];"),
        "core 0 starts core 1 at its vector table: {first}"
    );
    assert!(
        !outputs.kernels[1]
            .board_source
            .contains("SOPHRON_CORE_VECTORS")
    );
}

/// @relation(SPH-MC-011, scope=function, role=Verifies)
#[test]
fn a_doorbell_is_a_device_region_of_the_sender_and_an_interrupt_of_the_receiver() {
    let manifest = parse(MANIFEST).expect("valid manifest");
    let outputs = generate(&manifest).expect("outputs");
    let first = Table::parse(&outputs.table).expect("table of core 0");
    let server = 1;
    let entry = first.task(server).expect("server");
    let mut doorbell = false;
    for index in 0..entry.region_count {
        let region = first.region(entry.first_region + index).expect("region");
        doorbell |= region.base == 0xd002_0180 && region.attributes & REGION_DEVICE != 0;
    }
    assert!(doorbell, "the server can ring core 1");
    let irq = first.irq(0).expect("the doorbell interrupt of core 0");
    assert_eq!(
        (irq.irq, irq.owner, irq.bits),
        (64, 1, 1 << 2),
        "a source of the doorbell line"
    );
    let second = Table::parse(&outputs.cores[0].table).expect("table of core 1");
    let irq = second.irq(0).expect("the doorbell interrupt of core 1");
    assert_eq!((irq.irq, irq.owner), (64, 1));
}

/// @relation(SPH-MC-010, SPH-MC-011, scope=function, role=Verifies)
#[test]
fn a_send_or_a_post_across_cores_is_refused() {
    refused(
        &with(
            "restart_times = 3\nrestart_within_s = 10\n\n[[task]]\nname = \"warden\"",
            "restart_times = 3\nrestart_within_s = 10\nposts_to = [\"compute\"]\n\n[[task]]\nname = \"warden\"",
        ),
        "use a doorbell",
    );
}

/// @relation(SPH-MC-003, scope=function, role=Verifies)
#[test]
fn a_task_of_another_core_owns_no_peripheral_and_no_other_interrupt() {
    refused(
        &with(
            "[[peripheral]]\nname = \"bell_to_0\"",
            "[[peripheral]]\nname = \"spi1\"\nowner = \"compute\"\n\n[[peripheral]]\nname = \"bell_to_0\"",
        ),
        "only core 0 owns hardware",
    );
    refused(
        &with(
            "irq = 64\nowner = \"compute\"",
            "irq = 5\nowner = \"compute\"",
        ),
        "only core 0 owns hardware",
    );
}

/// @relation(SPH-MC-011, scope=function, role=Verifies)
#[test]
fn a_doorbell_rings_another_core_where_a_task_answers_it() {
    refused(
        &with(
            "name = \"bell_to_1\"\nowner = \"server\"",
            "name = \"bell_to_1\"\nowner = \"compute\"",
        ),
        "the core of its owner",
    );
    refused(
        &with("\n[[irq]]\nirq = 64\nowner = \"compute\"\nbit = 2\n", ""),
        "no task owns the doorbell interrupt",
    );
}

/// @relation(SPH-MC-004, scope=function, role=Verifies)
#[test]
fn each_core_has_a_safety_supervisor_of_its_own() {
    refused(
        &with("[[core]]\nindex = 1\nsupervisor = \"warden\"\n", ""),
        "has no core entry with its supervisor",
    );
    refused(
        &with("supervisor = \"warden\"", "supervisor = \"compute\""),
        "is not a safety task of that core",
    );
}

/// @relation(SPH-MC-004, scope=function, role=Verifies)
#[test]
fn a_safety_task_of_core_0_reads_no_cell_of_another_core() {
    refused(
        &with(
            "writer = \"compute\"\nreaders = [\"server\"]",
            "writer = \"compute\"\nreaders = [\"supervisor\"]",
        ),
        "which a task of core 1 writes",
    );
}

/// @relation(SPH-MC-002, scope=function, role=Verifies)
#[test]
fn a_task_on_a_core_that_the_family_does_not_have_is_refused() {
    refused(
        &with("core = 1\npriority = 1", "core = 2\npriority = 1"),
        "which the family does not have",
    );
}

/// @relation(SPH-MC-043, scope=function, role=Verifies)
#[test]
fn overlapping_areas_of_two_cores_are_refused() {
    let family = FAMILY.replacen(
        "task_data_base = 0x20050000",
        "task_data_base = 0x20030000",
        1,
    );
    let errors = Manifest::parse(MANIFEST, &catalogue_of(&family, BOARD)).expect_err("refused");
    let text: Vec<String> = errors.iter().map(ToString::to_string).collect();
    assert!(
        text.iter().any(|error| error.contains("overlap")),
        "{text:?}"
    );
    let board = BOARD.replacen(
        "kernel_data_base = 0x20040000",
        "kernel_data_base = 0x20000000",
        1,
    );
    let errors = Manifest::parse(MANIFEST, &catalogue_of(FAMILY, &board)).expect_err("refused");
    let text: Vec<String> = errors.iter().map(ToString::to_string).collect();
    assert!(
        text.iter().any(|error| error.contains("overlap")),
        "{text:?}"
    );
}

/// Each receiving task of a core owns its own source of the doorbell line, and nobody owns the line
/// itself (SPH-BLD-035).
/// @relation(SPH-BLD-035, SPH-PORT-066, scope=function, role=Verifies)
#[test]
fn each_source_has_one_owner_and_the_divided_line_has_none() {
    let manifest = parse(&with(
        "[[cell]]\nname = \"results\"",
        "[[irq]]\nirq = 65\nowner = \"supervisor\"\nbit = 3\n\n[[cell]]\nname = \"results\"",
    ))
    .expect("a second source of core 0 has an owner of its own");
    assert_eq!(manifest.for_core(0).irqs.len(), 2);
    refused(
        &with(
            "irq = 64\nowner = \"server\"",
            "irq = 28\nowner = \"server\"",
        ),
        "a line that the board divides into sources",
    );
    refused(
        &with(
            "[[cell]]\nname = \"results\"",
            "[[irq]]\nirq = 64\nowner = \"supervisor\"\nbit = 3\n\n[[cell]]\nname = \"results\"",
        ),
        "declared two times",
    );
}

/// @relation(SPH-BLD-035, scope=function, role=Verifies)
#[test]
fn a_source_with_a_line_number_or_a_used_bit_is_refused() {
    let catalogue = |board: &str| catalogue_of(FAMILY, board);
    let refused_board = |board: String, message: &str| {
        let errors = Manifest::parse(MANIFEST, &catalogue(&board))
            .expect_err("the board is refused")
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        assert!(
            errors.iter().any(|error| error.contains(message)),
            "{message}: {errors:?}"
        );
    };
    refused_board(
        BOARD.replacen("bit = 1\nirq = 65", "bit = 0\nirq = 65", 1),
        "used two times",
    );
    refused_board(
        BOARD.replacen("bit = 1\nirq = 65", "bit = 1\nirq = 28", 1),
        "which is an interrupt line",
    );
}

/// The family of the fixture with core 1 a RISC-V core of 6 task regions and the NAPOT rules, and the
/// board with core 1 on the RISC-V architecture layer (SPH-PORT-067).
fn riscv_core1() -> (String, String) {
    let family = FAMILY.replacen(
        "task_data_size = 0x00030000",
        "task_data_size = 0x00030000\ninstruction_set = \"riscv32imac\"\nfloat_abi = \"soft\"\nregion_rules = \"napot\"\ntask_regions = 6",
        1,
    );
    let board = BOARD.replacen(
        "kernel_data_size = 0x00010000",
        "kernel_data_size = 0x00010000\narchitecture = \"rv32\"",
        1,
    );
    (family, board)
}

/// @relation(SPH-PORT-067, SPH-PORT-068, SPH-BLD-005, scope=function, role=Verifies)
#[test]
fn a_task_of_a_riscv_core_gets_napot_regions_and_the_limit_of_its_core() {
    let (family, board) = riscv_core1();
    let manifest = Manifest::parse(MANIFEST, &catalogue_of(&family, &board)).expect("valid");
    let planned = plan(&manifest).expect("plan");
    for (task, regions) in manifest.tasks.iter().zip(planned.tasks.iter()) {
        for region in regions {
            if task.core == 1 && region.attributes & REGION_DEVICE == 0 {
                assert!(region.size.is_power_of_two(), "{}: {region:?}", task.name);
                assert_eq!(region.base % region.size, 0, "{}: {region:?}", task.name);
            }
        }
    }
    let outputs = generate(&manifest).expect("outputs");
    let first = Table::parse(&outputs.table).expect("core 0");
    let second = Table::parse(&outputs.cores[0].table).expect("core 1");
    assert_eq!(
        first.header().mpu_flags,
        hs_sophron_table::MPU_BACKGROUND_DISABLED | hs_sophron_table::MPU_PMSAV8
    );
    assert_eq!(
        second.header().mpu_flags,
        hs_sophron_table::MPU_BACKGROUND_DISABLED | hs_sophron_table::MPU_NAPOT
    );
    assert_eq!(first.header().region_limit, 8);
    assert_eq!(second.header().region_limit, 6);
}

/// @relation(SPH-PORT-068, scope=function, role=Verifies)
#[test]
fn a_core_whose_layer_disagrees_with_its_instruction_set_is_refused() {
    let (family, board) = riscv_core1();
    let arm_layer = board.replacen("architecture = \"rv32\"", "architecture = \"armv8m\"", 1);
    let errors = Manifest::parse(MANIFEST, &catalogue_of(&family, &arm_layer))
        .expect_err("refused")
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    assert!(
        errors.iter().any(|error| error.contains(
            "layer `armv8m` of core 1 does not agree with instruction set `riscv32imac`"
        )),
        "{errors:?}"
    );
    let unknown = family.replacen("region_rules = \"napot\"", "region_rules = \"pmsav8\"", 1);
    let errors = Manifest::parse(MANIFEST, &catalogue_of(&unknown, &board))
        .expect_err("refused")
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    assert!(
        errors
            .iter()
            .any(|error| error.contains("core 1: instruction set `riscv32imac`")),
        "{errors:?}"
    );
}

/// A task of a RISC-V core that needs more regions than its core gives is refused, though the family
/// gives more (SPH-PORT-068).
/// @relation(SPH-PORT-068, scope=function, role=Verifies)
#[test]
fn a_task_over_the_region_limit_of_its_core_is_refused() {
    let (family, board) = riscv_core1();
    let family = family.replacen("task_regions = 6", "task_regions = 2", 1);
    let manifest = Manifest::parse(MANIFEST, &catalogue_of(&family, &board)).expect("valid");
    let errors = plan(&manifest).expect_err("over the limit of core 1");
    assert!(
        errors
            .iter()
            .any(|error| error.contains("the target has 2")),
        "{errors:?}"
    );
}

/// The images of one core: a package of the RISC-V core links only the kernel and the tasks of that
/// core (SPH-BLD-036).
/// @relation(SPH-BLD-036, SPH-PORT-067, scope=function, role=Verifies)
#[test]
fn the_images_of_one_core_name_only_the_binaries_of_that_core() {
    let (family, board) = riscv_core1();
    let manifest = Manifest::parse(MANIFEST, &catalogue_of(&family, &board)).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let core1_tasks: Vec<&str> = outputs
        .tasks
        .iter()
        .filter(|image| image.core == 1)
        .map(|image| image.name.as_str())
        .collect();
    assert_eq!(core1_tasks, ["warden", "compute"]);
    let core1_kernels: Vec<String> = outputs
        .kernels
        .iter()
        .filter(|kernel| kernel.core == 1)
        .map(|kernel| kernel.binary())
        .collect();
    assert_eq!(core1_kernels, ["kernel-test-mc-board-core1"]);
    let out = std::env::temp_dir().join(format!("sophron-core1-images-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("output directory");
    hs_sophron_build::emit_core_images(&outputs, &out, 1).expect("write the inputs of core 1");
    assert!(out.join("start_compute.rs").exists());
    assert!(out.join("kernel_test-mc-board_core1.ld").exists());
    assert!(!out.join("start_server.rs").exists(), "no task of core 0");
    assert!(
        !out.join("kernel_test-mc-board.ld").exists(),
        "no kernel of core 0"
    );
    std::fs::remove_dir_all(&out).expect("clean up");
}

/// The kernel of each core gets the task code area, the task data area of its core and the shared
/// area, and no other area (SPH-BLD-057).
/// @relation(SPH-BLD-057, scope=function, role=Verifies)
#[test]
fn the_kernel_of_each_core_gets_the_task_areas_of_its_core() {
    let manifest = parse(MANIFEST).expect("valid manifest");
    let outputs = generate(&manifest).expect("outputs");
    let code = "hs_sophron_shim_core::Area { base: 0x10040000, size: 0x00040000 },";
    let shared = "hs_sophron_shim_core::Area { base: 0x20080000, size: 0x00001000 },";
    let data0 = "hs_sophron_shim_core::Area { base: 0x20010000, size: 0x00030000 },";
    let data1 = "hs_sophron_shim_core::Area { base: 0x20050000, size: 0x00030000 },";
    for kernel in &outputs.kernels {
        let text = &kernel.board_source;
        let start = text
            .find("const SOPHRON_TASK_AREAS")
            .expect("the kernel build gets the task areas");
        let areas = &text[start..];
        let areas = &areas[..areas.find("];").expect("the list ends")];
        let (own, other) = match kernel.core {
            0 => (data0, data1),
            1 => (data1, data0),
            core => panic!("no core {core} in the fixture"),
        };
        assert!(areas.contains(code), "core {}: {areas}", kernel.core);
        assert!(areas.contains(own), "core {}: {areas}", kernel.core);
        assert!(areas.contains(shared), "core {}: {areas}", kernel.core);
        assert!(!areas.contains(other), "core {}: {areas}", kernel.core);
    }
    assert_eq!(outputs.kernels.len(), 2, "one kernel for each core");
}
