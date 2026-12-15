// @relation(SPH-BLD-001, SPH-BLD-002, SPH-BLD-005, SPH-BLD-006, SPH-BLD-007, SPH-BLD-008, SPH-BLD-010, SPH-BLD-012, SPH-BLD-013, SPH-BLD-014, SPH-ARCH-V7M-008, SPH-CELL-004, SPH-STK-001, SPH-BLD-023, SPH-BLD-024, SPH-SHIM-038, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the build tool.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_build::{
    Catalogue, Manifest, ManifestError, generate, parse_board, parse_family, plan,
};
use hs_sophron_table::{
    Band, GRANT_FAULT_REPORT, GRANT_TASK_STATE, MPU_BACKGROUND_DISABLED, MPU_PMSAV8, REGION_DEVICE,
    REGION_EXECUTE, REGION_READ, REGION_WRITE, Table,
};

const VALID: &str = include_str!("manifests/valid.toml");
const FAMILY: &str = include_str!("manifests/boards/test-v7m/test-v7m.toml");
const BOARD: &str = include_str!("manifests/boards/test-v7m/test-board.toml");

/// The catalogue of a family and one board, from their texts.
fn catalogue_of(family: &str, board: &str) -> Catalogue {
    Catalogue {
        family_name: String::from("test-v7m"),
        family: parse_family(family).expect("test family"),
        boards: vec![(
            String::from("test-board"),
            parse_board(board, "test-v7m").expect("test board"),
        )],
    }
}

/// Parses a manifest against the test family and board.
fn parse(text: &str) -> Result<Manifest, Vec<ManifestError>> {
    Manifest::parse(text, &catalogue_of(FAMILY, BOARD))
}

/// Parses a manifest against the test board and a family with one text replaced.
fn parse_with_family(text: &str, old: &str, new: &str) -> Result<Manifest, Vec<ManifestError>> {
    assert!(FAMILY.contains(old), "family holds {old:?}");
    Manifest::parse(text, &catalogue_of(&FAMILY.replacen(old, new, 1), BOARD))
}

fn rule_errors(text: &str) -> Vec<String> {
    let errors = parse(text).expect_err("the manifest is invalid");
    errors.iter().map(ToString::to_string).collect()
}

fn with(old: &str, new: &str) -> String {
    assert!(VALID.contains(old), "fixture holds {old:?}");
    VALID.replacen(old, new, 1)
}

/// @relation(SPH-BLD-001, scope=function, role=Verifies)
#[test]
fn valid_manifest_parses() {
    let manifest = parse(VALID).expect("valid manifest");
    assert_eq!(manifest.tasks.len(), 3);
    assert_eq!(manifest.task_index("client"), Some(2));
    assert_eq!(manifest.cells[1].slots, Some(8));
}

/// @relation(SPH-BLD-002, scope=function, role=Verifies)
#[test]
fn unknown_field_is_a_syntax_error() {
    let text = with("budget_us = 200", "budget_us = 200\nbudget = 1");
    let errors = parse(&text).expect_err("unknown field");
    assert!(matches!(errors.as_slice(), [ManifestError::Syntax(_)]));
}

/// @relation(SPH-BLD-001, scope=function, role=Verifies)
#[test]
fn a_pinned_task_hash_is_accepted() {
    let pin = "sha256 = \"e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\"";
    let text = with("budget_us = 200", &format!("budget_us = 200\n{pin}"));
    let manifest = parse(&text).expect("a task may pin the hash of its executable");
    assert!(manifest.tasks.iter().any(|task| task.sha256.is_some()));
}

/// @relation(SPH-BLD-002, SPH-KRN-054, scope=function, role=Verifies)
#[test]
fn each_period_budget_rule_is_reported_with_a_message() {
    let cases = [
        ("period_us = 1200", "period_us = 0", "period of zero"),
        (
            "period_budget_us = 1200",
            "period_budget_us = 0",
            "period budget of zero",
        ),
        (
            "period_budget_us = 1200",
            "period_budget_us = 1300",
            "period budget greater than its period",
        ),
        (
            "period_budget_us = 1200",
            "period_budget_us = 200",
            "budget greater than its period budget",
        ),
    ];
    for (old, new, message) in cases {
        let errors = rule_errors(&with(old, new));
        assert!(
            errors.iter().any(|error| error.contains(message)),
            "{message}: {errors:?}"
        );
    }
}

/// @relation(SPH-BLD-002, scope=function, role=Verifies)
#[test]
fn each_rule_is_reported_with_a_message() {
    let cases = [
        (
            "priority = 2",
            "priority = 1",
            "the priority of a task is its position 2",
        ),
        (
            "band = \"qm\"\npriority = 2",
            "band = \"qm\"\npriority = 0",
            "above safety task",
        ),
        ("budget_us = 300", "budget_us = 0", "budget of zero"),
        (
            "sends_to = [\"sensor\"]",
            "sends_to = [\"nobody\"]",
            "unknown task `nobody`",
        ),
        ("posts_to = [\"client\"]", "posts_to = []", ""),
        (
            "restart_times = 3\nrestart_within_s = 10",
            "restart_times = 3\nrestart_within_s = 10\nposts_to = [\"sensor\"]",
            "QM task `client` posts to safety task",
        ),
        (
            "readers = [\"client\"]\n\n[[cell]]",
            "readers = [\"sensor\"]\n\n[[cell]]",
            "lists its writer as a reader",
        ),
        ("slots = 8", "slots = 6", "power of two"),
        (
            "owner = \"sensor\"\nbit = 1",
            "owner = \"sensor\"\nbit = 31",
            "the fault bit",
        ),
        (
            "supervisor = \"supervisor\"",
            "supervisor = \"client\"",
            "is not a safety task",
        ),
        ("name = \"stream\"", "name = \"reading\"", "used two times"),
        (
            "name = \"stream\"",
            "name = \"Stream\"",
            "not a Rust identifier",
        ),
    ];
    check_cases(&cases);
}

/// Applies each case to the valid manifest: an empty message means that the changed manifest is
/// valid, and any other message is a rule error that the changed manifest gives.
fn check_cases(cases: &[(&str, &str, &str)]) {
    for (old, new, expected) in cases {
        let text = with(old, new);
        if expected.is_empty() {
            assert!(parse(&text).is_ok(), "{new:?} is valid");
            continue;
        }
        let errors = rule_errors(&text);
        assert!(
            errors.iter().any(|error| error.contains(expected)),
            "{new:?}: expected {expected:?} in {errors:?}"
        );
    }
}

/// A QM task declares a policy and a safety task does not; the valid forms parse, and the old field is refused.
/// @relation(SPH-BLD-002, SPH-SUP-003, scope=function, role=Verifies)
#[test]
fn restart_policy_belongs_to_qm_tasks_and_has_one_of_its_forms() {
    let cases = [
        (
            "restart_times = 3\nrestart_within_s = 10\n",
            "",
            "QM task `client` declares no restart policy",
        ),
        (
            "stack_bytes = 1024\n",
            "stack_bytes = 1024\nrestart_times = 1\nrestart_within_s = 10\n",
            "safety task `supervisor` declares a restart policy",
        ),
        (
            "restart_times = 3\nrestart_within_s = 10",
            "restart_times = 3\nrestart_within = \"always\"",
            "not \"forever\"",
        ),
        (
            "restart_times = 3\nrestart_within_s = 10",
            "restart_times = 3\nrestart_within = \"forever\"",
            "",
        ),
        (
            "restart_times = 3\nrestart_within_s = 10",
            "restart_times = 0",
            "",
        ),
        (
            "restart_times = 3\nrestart_within_s = 10",
            "restart_limit = 3",
            "unknown field `restart_limit`",
        ),
    ];
    check_cases(&cases);
}

/// N and T stay inside their bounds, and a policy gives exactly one window, or none with N of 0.
/// @relation(SPH-BLD-002, SPH-SUP-004, scope=function, role=Verifies)
#[test]
fn restart_policy_bounds_and_windows_are_checked() {
    let cases = [
        (
            "restart_times = 3\nrestart_within_s = 10",
            "restart_times = 9\nrestart_within_s = 10",
            "the largest is 8",
        ),
        (
            "restart_times = 3\nrestart_within_s = 10",
            "restart_times = 3\nrestart_within_s = 0",
            "restart window of 0 s",
        ),
        (
            "restart_times = 3\nrestart_within_s = 10",
            "restart_times = 3\nrestart_within_s = 86401",
            "restart window of 86401 s",
        ),
        (
            "restart_times = 3\nrestart_within_s = 10",
            "restart_times = 0\nrestart_within_s = 10",
            "with `restart_times = 0`",
        ),
        (
            "restart_times = 3\nrestart_within_s = 10",
            "restart_within_s = 10",
            "without `restart_times`",
        ),
        (
            "restart_times = 3\nrestart_within_s = 10",
            "restart_times = 3",
            "gives no restart window",
        ),
        (
            "restart_times = 3\nrestart_within_s = 10",
            "restart_times = 3\nrestart_within = \"forever\"\nrestart_within_s = 10",
            "both `restart_within` and `restart_within_s`",
        ),
    ];
    check_cases(&cases);
}

/// @relation(SPH-BLD-002, scope=function, role=Verifies)
#[test]
fn safety_task_may_not_read_a_qm_cell() {
    let text = format!(
        "{VALID}\n[[cell]]\nname = \"qm_out\"\nvalue_type = \"u32\"\nwords = 1\nwriter = \"client\"\nreaders = [\"sensor\"]\n"
    );
    let errors = rule_errors(&text);
    assert!(
        errors
            .iter()
            .any(|error| error.contains("safety task `sensor` reads cell `qm_out`"))
    );
}

/// @relation(SPH-BLD-002, scope=function, role=Verifies)
#[test]
fn send_downwards_is_refused() {
    let text = with(
        "posts_to = [\"client\"]",
        "posts_to = [\"client\"]\nsends_to = [\"client\"]",
    );
    let errors = rule_errors(&text);
    assert!(
        errors
            .iter()
            .any(|error| error.contains("does not have a higher priority"))
    );
}

/// The valid manifest on a PMSAv8 family of the test board.
fn pmsav8_manifest() -> Manifest {
    let family = FAMILY
        .replacen(
            "instruction_set = \"thumbv7em\"",
            "instruction_set = \"thumbv8m\"",
            1,
        )
        .replacen("region_rules = \"pmsav7\"", "region_rules = \"pmsav8\"", 1);
    let board = BOARD.replacen(
        "architecture = \"armv7m-hf\"",
        "architecture = \"armv8m-hf\"",
        1,
    );
    Manifest::parse(VALID, &catalogue_of(&family, &board)).expect("valid manifest")
}

/// @relation(SPH-BLD-005, scope=function, role=Verifies)
#[test]
fn region_plan_obeys_the_pmsav8_rules() {
    let manifest = pmsav8_manifest();
    let plan = plan(&manifest).expect("plan fits");
    let mut odd_sized = false;
    for regions in &plan.tasks {
        for region in regions {
            assert!(region.size >= 32 && region.size % 32 == 0, "{region:?}");
            assert_eq!(region.base % 32, 0, "{region:?} is on a 32-byte boundary");
            odd_sized |= !region.size.is_power_of_two();
        }
    }
    assert!(
        odd_sized,
        "a PMSAv8 region is not rounded up to a power of two"
    );
    let code = &plan.tasks[2][0];
    let manifest_code = manifest.tasks[2].code_bytes;
    assert_eq!(
        code.size,
        manifest_code.div_ceil(32) * 32,
        "a code region keeps its size"
    );
}

/// @relation(SPH-BLD-007, scope=function, role=Verifies)
#[test]
fn image_table_records_the_region_rules() {
    let flags = |manifest: &Manifest| {
        let table = generate(manifest).expect("outputs").table;
        Table::parse(&table)
            .expect("valid table")
            .header()
            .mpu_flags
    };
    assert_eq!(
        flags(&parse(VALID).expect("valid manifest")),
        MPU_BACKGROUND_DISABLED
    );
    assert_eq!(
        flags(&pmsav8_manifest()),
        MPU_BACKGROUND_DISABLED | MPU_PMSAV8
    );
    assert_eq!(flags(&host_manifest()), 0);
}

/// @relation(SPH-BLD-005, scope=function, role=Verifies)
#[test]
fn region_plan_obeys_the_pmsav7_rules() {
    let manifest = parse(VALID).expect("valid manifest");
    let plan = plan(&manifest).expect("plan fits");
    let mut all = Vec::new();
    for (task, regions) in manifest.tasks.iter().zip(plan.tasks.iter()) {
        for region in regions {
            assert!(
                region.size.is_power_of_two() && region.size >= 32,
                "{region:?}"
            );
            assert_eq!(
                region.base % region.size,
                0,
                "{region:?} is aligned to its size"
            );
            all.push((task.name.clone(), region.clone()));
        }
    }
    let sensor = &plan.tasks[1];
    let labels: Vec<_> = sensor
        .iter()
        .map(|region| (region.label.as_str(), region.attributes))
        .collect();
    assert_eq!(
        labels,
        [
            ("sensor.code", REGION_READ | REGION_EXECUTE),
            ("sensor.data", REGION_READ | REGION_WRITE),
            ("cell.reading", REGION_READ | REGION_WRITE),
            ("cell.stream", REGION_READ | REGION_WRITE),
            (
                "peripheral.spi1",
                REGION_READ | REGION_WRITE | REGION_DEVICE
            ),
        ]
    );
    let client = &plan.tasks[2];
    assert!(
        client
            .iter()
            .any(|region| region.label == "cell.reading" && region.attributes == REGION_READ)
    );
    let memory: Vec<_> = all
        .iter()
        .filter(|(_, region)| !region.label.starts_with("peripheral"))
        .collect();
    for (index, (_, first)) in memory.iter().enumerate() {
        for (_, second) in &memory[index + 1..] {
            let same = first.label == second.label;
            let disjoint =
                first.base + first.size <= second.base || second.base + second.size <= first.base;
            assert!(same || disjoint, "{first:?} overlaps {second:?}");
        }
    }
}

/// @relation(SPH-BLD-005, scope=function, role=Verifies)
#[test]
fn too_many_regions_is_refused() {
    let manifest =
        parse_with_family(VALID, "task_regions = 8", "task_regions = 4").expect("valid manifest");
    let errors = plan(&manifest).expect_err("sensor needs five regions");
    assert!(
        errors
            .iter()
            .any(|error| error.contains("task `sensor` needs 5 regions; the target has 4"))
    );
}

/// @relation(SPH-BLD-005, scope=function, role=Verifies)
#[test]
fn memory_exhaustion_is_refused() {
    let manifest =
        parse_with_family(VALID, "size = 0x00080000", "size = 0x00001000").expect("valid manifest");
    assert!(plan(&manifest).is_err());
}

/// @relation(SPH-BLD-007, scope=function, role=Verifies)
#[test]
fn image_table_matches_the_manifest() {
    let manifest = parse(VALID).expect("valid manifest");
    let outputs = generate(&manifest).expect("outputs");
    let table = Table::parse(&outputs.table).expect("valid table");
    let header = table.header();
    assert_eq!(
        (header.task_count, header.irq_count, header.region_count),
        (3, 1, 11)
    );
    assert_eq!(header.fault_bits, 1 << 31);
    assert_eq!(header.region_limit, 8);
    let client = table.task(2).expect("client");
    assert_eq!(&client.name[..6], b"client");
    assert_eq!(client.band, Band::Qm);
    assert_eq!(client.send_mask, 0b010);
    assert_eq!((client.restart_times, client.restart_window_s), (3, 10));
    assert_eq!(table.task(1).expect("sensor").post_mask, 0b100);
    let irq = table.irq(0).expect("irq");
    assert_eq!((irq.irq, irq.owner, irq.bits), (23, 1, 0b10));
}

/// @relation(SPH-BLD-006, scope=function, role=Verifies)
#[test]
fn handles_are_generated_only_for_granted_cells() {
    let manifest = parse(VALID).expect("valid manifest");
    let rust = generate(&manifest).expect("outputs").rust;
    assert!(rust.contains("pub struct SensorHandles {"));
    assert!(rust.contains("pub reading_writer: hs_sophron_cell::CellWriter<'static, u64, 2>,"));
    assert!(rust.contains("pub stream_reader: hs_sophron_cell::RingReader<'static, u32, 1, 8>,"));
    let supervisor = rust
        .split("pub struct SupervisorHandles {")
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .expect("supervisor handles");
    assert!(
        !supervisor.contains("reading"),
        "the supervisor gets no cell handle"
    );
    assert!(rust.contains("link_section = \".sophron.table\""));
}

/// @relation(SPH-BLD-008, SPH-PROC-022, scope=function, role=Verifies)
#[test]
fn output_is_deterministic() {
    let manifest = parse(VALID).expect("valid manifest");
    let first = generate(&manifest).expect("outputs");
    let second = generate(&parse(VALID).expect("valid manifest")).expect("outputs");
    assert_eq!(first, second);
}

fn region<'plan>(
    plan: &'plan hs_sophron_build::Plan,
    task: usize,
    label: &str,
) -> &'plan hs_sophron_build::Region {
    plan.tasks[task]
        .iter()
        .find(|region| region.label == label)
        .unwrap_or_else(|| panic!("task {task} has region {label}"))
}

/// @relation(SPH-BLD-012, scope=function, role=Verifies)
#[test]
fn pinned_task_keeps_its_bases_when_another_task_is_added() {
    let pinned = with(
        "stack_bytes = 4096\nrestart_times = 3\nrestart_within_s = 10",
        "stack_bytes = 4096\ncode_base = 0x08080000\ndata_base = 0x20040000\nrestart_times = 3\nrestart_within_s = 10",
    );
    let before = plan(&parse(&pinned).expect("valid manifest")).expect("plan fits");
    let grown = format!(
        "{pinned}\n[[task]]\nname = \"extra\"\nentry = \"tasks::extra\"\nband = \"qm\"\npriority = 3\nbudget_us = 100\nperiod_us = 400\nperiod_budget_us = 400\nstack_bytes = 65536\ncode_bytes = 131072\nrestart_times = 0\n"
    );
    let after = plan(&parse(&grown).expect("valid manifest")).expect("plan fits");
    for label in ["client.code", "client.data"] {
        assert_eq!(
            region(&before, 2, label),
            region(&after, 2, label),
            "{label}"
        );
    }
    assert_eq!(region(&after, 2, "client.code").base, 0x0808_0000);
    assert_eq!(region(&after, 2, "client.data").base, 0x2004_0000);
}

/// @relation(SPH-BLD-012, scope=function, role=Verifies)
#[test]
fn pinned_base_that_breaks_the_region_rules_is_refused() {
    let misaligned = with(
        "stack_bytes = 4096\nrestart_times = 3\nrestart_within_s = 10",
        "stack_bytes = 4096\ndata_base = 0x20000100\nrestart_times = 3\nrestart_within_s = 10",
    );
    let errors = plan(&parse(&misaligned).expect("valid manifest"))
        .expect_err("a base not aligned to the region size");
    assert!(
        errors.iter().any(|error| error.contains("client.data")),
        "{errors:?}"
    );
    let outside = with(
        "stack_bytes = 4096\nrestart_times = 3\nrestart_within_s = 10",
        "stack_bytes = 4096\ncode_base = 0x30000000\nrestart_times = 3\nrestart_within_s = 10",
    );
    let errors =
        plan(&parse(&outside).expect("valid manifest")).expect_err("a base outside task flash");
    assert!(
        errors.iter().any(|error| error.contains("client.code")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-012, scope=function, role=Verifies)
#[test]
fn overlapping_pinned_bases_are_refused() {
    let both = with(
        "stack_bytes = 2048\nposts_to",
        "stack_bytes = 2048\ndata_base = 0x20040000\nposts_to",
    )
    .replacen(
        "stack_bytes = 4096\nrestart_times = 3\nrestart_within_s = 10",
        "stack_bytes = 4096\ndata_base = 0x20040000\nrestart_times = 3\nrestart_within_s = 10",
        1,
    );
    let errors =
        plan(&parse(&both).expect("valid manifest")).expect_err("two pinned regions overlap");
    assert!(
        errors.iter().any(|error| error.contains("overlaps")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-005, scope=function, role=Verifies)
#[test]
fn data_region_holds_the_stack_and_the_static_data() {
    let text = with(
        "stack_bytes = 4096\nrestart_times = 3\nrestart_within_s = 10",
        "stack_bytes = 4096\ndata_bytes = 1024\nrestart_times = 3\nrestart_within_s = 10",
    );
    let planned = plan(&parse(&text).expect("valid manifest")).expect("plan fits");
    assert_eq!(
        region(&planned, 2, "client.data").size,
        8192,
        "4096 + 1024 rounds up to 8192"
    );
}

/// @relation(SPH-BLD-012, scope=function, role=Verifies)
#[test]
fn block_pinned_at_the_top_of_memory_is_not_free_space() {
    let family = FAMILY.replacen("base = 0x20000000", "base = 0xFFF80000", 1);
    let board = BOARD
        .replacen(
            "base = 0x20000000\nsize = 0x00100000",
            "base = 0xFFF80000\nsize = 0x00080000",
            1,
        )
        .replacen("base = 0x20080000", "base = 0x20000000", 1);
    let text = VALID.replacen(
        "stack_bytes = 4096\nrestart_times = 3\nrestart_within_s = 10",
        "stack_bytes = 4096\ndata_base = 0xFFFFE000\nrestart_times = 3\nrestart_within_s = 10",
        1,
    );
    let manifest = Manifest::parse(&text, &catalogue_of(&family, &board)).expect("valid manifest");
    let planned = plan(&manifest).expect("plan fits");
    let pinned = region(&planned, 2, "client.data");
    for regions in &planned.tasks {
        for other in regions
            .iter()
            .filter(|r| !r.label.starts_with("peripheral") && r.label != pinned.label)
        {
            let disjoint = u64::from(other.base) + u64::from(other.size) <= u64::from(pinned.base)
                || u64::from(pinned.base) + u64::from(pinned.size) <= u64::from(other.base);
            assert!(disjoint, "{other:?} overlaps {pinned:?}");
        }
    }
}

fn task_image<'out>(
    outputs: &'out hs_sophron_build::Outputs,
    name: &str,
) -> &'out hs_sophron_build::TaskImage {
    outputs
        .tasks
        .iter()
        .find(|image| image.name == name)
        .unwrap_or_else(|| panic!("task image {name}"))
}

/// The valid manifest on a host family of the test board.
fn host_manifest() -> Manifest {
    let host_family = FAMILY
        .replacen(
            "instruction_set = \"thumbv7em\"",
            "instruction_set = \"host\"",
            1,
        )
        .replacen("float_abi = \"hard\"", "float_abi = \"native\"", 1)
        .replacen("region_rules = \"pmsav7\"", "region_rules = \"none\"", 1)
        .replacen("task_regions = 8", "task_regions = 0", 1);
    let host_board = BOARD.replacen("architecture = \"armv7m-hf\"", "architecture = \"host\"", 1);
    Manifest::parse(VALID, &catalogue_of(&host_family, &host_board)).expect("valid manifest")
}

/// @relation(SPH-BLD-010, scope=function, role=Verifies)
#[test]
fn each_task_of_a_target_gets_its_own_image() {
    let outputs = generate(&parse(VALID).expect("valid manifest")).expect("outputs");
    let names: Vec<_> = outputs
        .tasks
        .iter()
        .map(|image| image.name.as_str())
        .collect();
    assert_eq!(names, ["supervisor", "sensor", "client"]);
    let host_outputs = generate(&host_manifest()).expect("outputs");
    assert!(
        host_outputs.tasks.is_empty(),
        "the host port links one process"
    );
}

/// @relation(SPH-BLD-010, SPH-ARCH-V7M-008, SPH-SHIM-038, scope=function, role=Verifies)
#[test]
fn task_linker_script_places_the_image_in_its_regions() {
    let manifest = parse(VALID).expect("valid manifest");
    let planned = plan(&manifest).expect("plan fits");
    let outputs = generate(&manifest).expect("outputs");
    let script = &task_image(&outputs, "client").linker_script;
    let code = region(&planned, 2, "client.code");
    let data = region(&planned, 2, "client.data");
    assert!(
        script.contains(&format!(
            "CODE : ORIGIN = 0x{:08x}, LENGTH = 0x{:08x}",
            code.base, code.size
        )),
        "{script}"
    );
    assert!(
        script.contains(&format!(
            "DATA : ORIGIN = 0x{:08x}, LENGTH = 0x{:08x}",
            data.base, data.size
        )),
        "{script}"
    );
    assert!(script.contains("ENTRY(_sophron_task_start)"));
    assert!(
        script.contains("ASSERT((_sophron_task_start & ~1) == ORIGIN(CODE)"),
        "the entry is the code base: {script}"
    );
    assert!(
        script.contains("__sophron_stack_top = ORIGIN(DATA) + 0x00001000;"),
        "the stack is at the bottom of the data region, so an overflow leaves the region: {script}"
    );
    assert!(
        script.contains(".data ORIGIN(DATA) + 0x00001000"),
        "{script}"
    );
}

/// @relation(SPH-BLD-010, SPH-BLD-006, scope=function, role=Verifies)
#[test]
fn task_image_names_only_the_cells_of_its_task() {
    let manifest = parse(VALID).expect("valid manifest");
    let planned = plan(&manifest).expect("plan fits");
    let outputs = generate(&manifest).expect("outputs");
    let client = task_image(&outputs, "client");
    let reading = region(&planned, 2, "cell.reading");
    assert!(
        client
            .linker_script
            .contains(&format!("__sophron_cell_reading = 0x{:08x};", reading.base))
    );
    assert!(
        client
            .rust
            .contains("reading_reader: __sophron_cell_reading.reader()"),
        "{}",
        client.rust
    );
    let supervisor = task_image(&outputs, "supervisor");
    assert!(
        !supervisor.linker_script.contains("__sophron_cell_"),
        "the supervisor uses no cell"
    );
    assert!(!supervisor.rust.contains("__sophron_cell_"));
}

/// A task image depends on its own regions and on the cells that it uses. The manifest pins all
/// of them for a qualified task.
fn pin_client(text: &str) -> String {
    text.replacen(
        "stack_bytes = 4096\nrestart_times = 3\nrestart_within_s = 10",
        "stack_bytes = 4096\ncode_base = 0x08080000\ndata_base = 0x20040000\nrestart_times = 3\nrestart_within_s = 10",
        1,
    )
    .replacen("words = 2\n", "words = 2\nbase = 0x20050000\n", 1)
    .replacen("slots = 8\n", "slots = 8\nbase = 0x20050100\n", 1)
}

/// @relation(SPH-BLD-013, SPH-BLD-014, scope=function, role=Verifies)
#[test]
fn task_image_does_not_change_when_another_task_changes() {
    let pinned = pin_client(VALID);
    let before = generate(&parse(&pinned).expect("valid manifest")).expect("outputs");
    let changed = pinned
        .replacen(
            "budget_us = 300\nstack_bytes = 2048",
            "budget_us = 900\nstack_bytes = 8192",
            1,
        )
        .replacen("name = \"spi1\"", "name = \"spi2\"", 1);
    let after = generate(&parse(&changed).expect("valid manifest")).expect("outputs");
    assert_eq!(task_image(&before, "client"), task_image(&after, "client"));
    assert_ne!(task_image(&before, "sensor"), task_image(&after, "sensor"));
}

/// @relation(SPH-BLD-013, scope=function, role=Verifies)
#[test]
fn unpinned_cell_can_move_the_image_of_a_pinned_task() {
    let regions_only = with(
        "stack_bytes = 4096\nrestart_times = 3\nrestart_within_s = 10",
        "stack_bytes = 4096\ncode_base = 0x08080000\ndata_base = 0x20040000\nrestart_times = 3\nrestart_within_s = 10",
    );
    let before = generate(&parse(&regions_only).expect("valid manifest")).expect("outputs");
    let grown = regions_only.replacen(
        "period_budget_us = 1200\nstack_bytes = 2048",
        "period_budget_us = 1200\nstack_bytes = 8192",
        1,
    );
    let after = generate(&parse(&grown).expect("valid manifest")).expect("outputs");
    assert_ne!(
        task_image(&before, "client"),
        task_image(&after, "client"),
        "the client holds the cell addresses, so its cells need pins too"
    );
}

/// @relation(SPH-BLD-010, scope=function, role=Verifies)
#[test]
fn declarations_hold_types_and_constants_but_no_storage() {
    let outputs = generate(&parse(VALID).expect("valid manifest")).expect("outputs");
    let declarations = &outputs.declarations;
    assert!(declarations.contains("pub struct ClientHandles {"));
    assert!(declarations.contains("pub mod ids {"));
    assert!(!declarations.contains("static SOPHRON"), "{declarations}");
    assert!(!declarations.contains("pub static"), "{declarations}");
}

/// @relation(SPH-BLD-047, scope=function, role=Verifies)
#[test]
fn start_code_calls_the_entry_through_the_task_trait() {
    let target = generate(&parse(VALID).expect("valid manifest")).expect("outputs");
    let client = task_image(&target, "client");
    assert!(
        client.rust.contains(
            "    <tasks::Client as hs_sophron_task::Task>::run(sys, start, timer, handles);"
        ),
        "{}",
        client.rust
    );
    let host = generate(&host_manifest()).expect("outputs").host_start;
    assert!(
        host.contains(
            "    <tasks::Client as hs_sophron_task::Task>::run(sys, start, timer, client_handles());"
        ),
        "{host}"
    );
}

/// @relation(SPH-BLD-010, SPH-CELL-004, scope=function, role=Verifies)
#[test]
fn host_start_holds_the_storage_that_the_declarations_omit() {
    let target = generate(&parse(VALID).expect("valid manifest")).expect("outputs");
    assert!(
        target.host_start.is_empty(),
        "a target with an MPU starts each task from its own image"
    );
    let start = generate(&host_manifest()).expect("outputs").host_start;
    assert!(start.contains("static SOPHRON"), "{start}");
    assert!(
        start.contains("pub fn client_handles() -> ClientHandles {"),
        "{start}"
    );
    assert!(start.contains("pub fn host_entries()"), "{start}");
    assert!(
        !start.contains("pub struct ClientHandles"),
        "the task library declares the handle types: {start}"
    );
}

/// Gives the deepest nesting of braces in `text`.
fn brace_depth(text: &str) -> usize {
    let mut depth = 0_usize;
    let mut deepest = 0_usize;
    for character in text.chars() {
        if character == '{' {
            depth += 1;
            deepest = deepest.max(depth);
        }
        if character == '}' {
            depth -= 1;
        }
    }
    deepest
}

/// The kernel crates lint the generated file with the workspace limit on nesting
/// (`excessive-nesting-threshold` of `clippy.toml`), so each step of the look-up is one flat
/// `let ... else` with its own message.
/// @relation(SPH-PORT-026, SPH-BLD-037, scope=function, role=Verifies)
#[test]
fn the_look_up_of_each_peripheral_is_a_flat_sequence_of_checks() {
    let outputs = generate(&parse(VALID).expect("valid manifest")).expect("outputs");
    let text = &outputs.task_peripherals;
    let start = text
        .find("const SOPHRON_TASK_PERIPHERALS")
        .expect("the constant");
    let end = start
        + text[start..]
            .find("\n];\n")
            .expect("the end of the constant");
    let constant = &text[start..end];
    assert!(!constant.contains("if let"), "{constant}");
    assert_eq!(brace_depth(constant), 2, "{constant}");
    let steps = [
        "let Some(peripheral) = chip::task_peripheral(\"spi1\") else {\n            panic!(\"the chip layer does not support peripheral `spi1`\")\n        };",
        "let Some(peripheral) = chip::with_pins(peripheral, &SOPHRON_PINS_0) else {\n            panic!(\"the chip layer does not accept the pins of peripheral `spi1`\")\n        };",
        "let Some(peripheral) = chip::with_vbus_detect(peripheral, None) else {",
        "let Some(peripheral) = chip::with_card_detect(peripheral, None) else {",
        "        peripheral\n    },",
    ];
    let mut from = 0;
    for step in steps {
        let found = constant[from..].find(step);
        let Some(found) = found else {
            panic!("the step `{step}` does not follow the step before it: {constant}");
        };
        from += found + step.len();
    }
}

/// @relation(SPH-PORT-026, scope=function, role=Verifies)
#[test]
fn the_kernel_looks_up_each_peripheral_of_a_task_in_the_chip_layer() {
    let outputs = generate(&parse(VALID).expect("valid manifest")).expect("outputs");
    let text = &outputs.task_peripherals;
    assert!(
        text.contains("const SOPHRON_TASK_PERIPHERALS: &[chip::TaskPeripheral] = &["),
        "{text}"
    );
    assert!(
        text.contains("chip::task_peripheral(\"spi1\")"),
        "spi1 is looked up: {text}"
    );
    assert!(
        text.contains("panic!(\"the chip layer does not support peripheral `spi1`\")"),
        "the failure names spi1: {text}"
    );
    assert_eq!(
        text.matches("chip::task_peripheral(").count(),
        1,
        "only the peripherals of the manifest: {text}"
    );
}

/// @relation(SPH-BLD-006, scope=function, role=Verifies)
#[test]
fn the_declarations_name_each_task_in_index_order() {
    let manifest = parse(VALID).expect("valid manifest");
    let outputs = generate(&manifest).expect("outputs");
    assert!(
        outputs.declarations.contains(
            "pub const TASK_NAMES: [&str; TASK_COUNT as usize] = [\"supervisor\", \"sensor\", \"client\", ];"
        ),
        "{}",
        outputs.declarations
    );
}

/// @relation(SPH-BLD-023, scope=function, role=Verifies)
#[test]
fn grants_reach_the_task_record_and_the_debug_flag_reaches_the_header() {
    let text = with(
        "posts_to = [\"client\"]",
        "posts_to = [\"client\"]\ngrants = [\"fault_report\", \"task_state\"]",
    );
    let manifest = parse(&text).expect("valid");
    let table_bytes = generate(&manifest).expect("outputs").table;
    let table = Table::parse(&table_bytes).expect("table");
    assert_eq!(
        table.task(1).map(|entry| entry.grants),
        Some(GRANT_FAULT_REPORT | GRANT_TASK_STATE)
    );
    assert_eq!(table.task(2).map(|entry| entry.grants), Some(0));
    assert!(!table.header().debug_image, "a release build by default");
    let debug = parse(&text).expect("valid").with_debug_build(true);
    let table_bytes = generate(&debug).expect("outputs").table;
    assert!(
        Table::parse(&table_bytes)
            .expect("table")
            .header()
            .debug_image
    );
}

/// @relation(SPH-BLD-023, scope=function, role=Verifies)
#[test]
fn a_release_build_refuses_the_fault_report_to_a_qm_task() {
    let text = with(
        "sends_to = [\"sensor\"]",
        "sends_to = [\"sensor\"]\ngrants = [\"fault_report\"]",
    );
    let manifest = parse(&text).expect("the grant is valid in a debug build");
    let errors = generate(&manifest).expect_err("a release build refuses it");
    assert!(
        errors
            .iter()
            .any(|error| error.contains("QM task `client` has the fault report in a release build")),
        "{errors:?}"
    );
    assert!(generate(&manifest.with_debug_build(true)).is_ok());
    let state = with(
        "sends_to = [\"sensor\"]",
        "sends_to = [\"sensor\"]\ngrants = [\"task_state\"]",
    );
    assert!(
        generate(&parse(&state).expect("valid")).is_ok(),
        "any task may read the state"
    );
}

/// @relation(SPH-BLD-023, scope=function, role=Verifies)
#[test]
fn an_unknown_or_repeated_grant_stops_the_build() {
    check_cases(&[
        (
            "sends_to = [\"sensor\"]",
            "sends_to = [\"sensor\"]\ngrants = [\"restart\"]",
            "task `client` states unknown grant `restart`",
        ),
        (
            "sends_to = [\"sensor\"]",
            "sends_to = [\"sensor\"]\ngrants = [\"task_state\", \"task_state\"]",
            "task `client` states grant `task_state` two times",
        ),
        (
            "sends_to = [\"sensor\"]",
            "sends_to = [\"sensor\"]\ngrants = [\"task_state\"]\ndebug_grants = [\"task_state\"]",
            "task `client` states grant `task_state` two times",
        ),
        (
            "sends_to = [\"sensor\"]",
            "sends_to = [\"sensor\"]\ndebug_grants = [\"restart\"]",
            "task `client` states unknown grant `restart`",
        ),
    ]);
}

/// @relation(SPH-BLD-023, scope=function, role=Verifies)
#[test]
fn a_debug_grant_is_in_the_table_of_a_debug_build_only() {
    let text = with(
        "sends_to = [\"sensor\"]",
        "sends_to = [\"sensor\"]\ndebug_grants = [\"fault_report\"]",
    );
    let manifest = parse(&text).expect("valid");
    let release = generate(&manifest)
        .expect("a release build leaves the grant out")
        .table;
    let table = Table::parse(&release).expect("table");
    assert_eq!(table.task(2).map(|entry| entry.grants), Some(0));
    let debug = generate(&manifest.with_debug_build(true))
        .expect("outputs")
        .table;
    let table = Table::parse(&debug).expect("table");
    assert_eq!(
        table.task(2).map(|entry| entry.grants),
        Some(GRANT_FAULT_REPORT)
    );
}

/// The test manifest with the sensor as the watchdog task, the client watched in 0.1 s to 0.5 s, and
/// the supervisor watched in 0 s to 0.3 s.
fn watched() -> String {
    VALID
        .replacen(
            "supervisor = \"supervisor\"",
            "supervisor = \"supervisor\"\nwatchdog = \"sensor\"",
            1,
        )
        .replacen(
            "stack_bytes = 1024\n",
            "stack_bytes = 1024\nposts_to = [\"sensor\"]\nwatch_min_ds = 0\nwatch_max_ds = 3\n",
            1,
        )
        .replacen(
            "posts_to = [\"client\"]",
            "posts_to = [\"client\"]\ngrants = [\"fault_report\", \"task_state\"]",
            1,
        )
        .replacen(
            "sends_to = [\"sensor\"]",
            "sends_to = [\"sensor\"]\nwatch_min_ds = 1\nwatch_max_ds = 5",
            1,
        )
}

/// @relation(SPH-BLD-024, scope=function, role=Verifies)
#[test]
fn the_watchdog_task_gets_the_windows_and_the_check_in_bit() {
    let manifest = parse(&watched()).expect("valid");
    let declarations = generate(&manifest).expect("outputs").declarations;
    for expected in [
        "pub const WATCH_MIN_DS: [u16; hs_sophron_task::MAX_TASKS] = [0, 0, 1, 0,",
        "pub const WATCH_MAX_DS: [u16; hs_sophron_task::MAX_TASKS] = [3, 0, 5, 0,",
        "pub const SAFETY_TASKS: hs_sophron_task::TaskMask = 0b11;",
        "pub const WATCHDOG_CHECK_IN_BIT: u32 = 1 << 2;",
    ] {
        assert!(
            declarations.contains(expected),
            "{expected}\n{declarations}"
        );
    }
}

/// @relation(SPH-BLD-024, scope=function, role=Verifies)
#[test]
fn watch_windows_follow_the_rules_of_the_watchdog_task() {
    let base = watched();
    let cases = [
        (
            "watch_min_ds = 1\nwatch_max_ds = 5",
            "watch_max_ds = 5",
            "task `client` gives `watch_max_ds` without `watch_min_ds`",
        ),
        (
            "watch_min_ds = 1\nwatch_max_ds = 5",
            "watch_min_ds = 5\nwatch_max_ds = 5",
            "task `client` has a watch window whose minimum is not less than its maximum",
        ),
        (
            "watchdog = \"sensor\"\n",
            "",
            "the manifest gives watch windows and names no watchdog task",
        ),
        (
            "sends_to = [\"sensor\"]\n",
            "",
            "watched task `client` may not send to watchdog task `sensor`",
        ),
        (
            "posts_to = [\"sensor\"]\n",
            "",
            "the supervisor may not post to watchdog task `sensor`",
        ),
        (
            "grants = [\"fault_report\", \"task_state\"]",
            "grants = [\"task_state\"]",
            "watchdog task `sensor` does not have the fault report and the task state query",
        ),
        (
            "watchdog = \"sensor\"",
            "watchdog = \"nobody\"",
            "the watchdog task `nobody` is not a task",
        ),
    ];
    for (old, new, expected) in cases {
        assert!(base.contains(old), "the fixture holds {old:?}");
        let text = base.replacen(old, new, 1);
        let errors: Vec<String> = parse(&text)
            .expect_err("the manifest is invalid")
            .iter()
            .map(ToString::to_string)
            .collect();
        assert!(
            errors.iter().any(|error| error.contains(expected)),
            "{new:?}: expected {expected:?} in {errors:?}"
        );
    }
}

/// The kernel executable holds the image table: the table is in the start code of the kernel, its
/// linker script keeps the table section, and no task image holds it (SPH-BLD-014).
/// @relation(SPH-BLD-014, scope=function, role=Verifies)
#[test]
fn the_kernel_executable_holds_the_image_table_and_no_task_image_does() {
    let outputs = generate(&parse(VALID).expect("valid manifest")).expect("outputs");
    assert!(
        outputs.rust.contains("pub static SOPHRON_TABLE:"),
        "the kernel start code"
    );
    assert!(outputs.rust.contains("link_section = \".sophron.table\""));
    let kernel = outputs.kernels.first().expect("a kernel image");
    assert!(
        kernel.linker_script.contains("KEEP(*(.sophron.table))"),
        "{}",
        kernel.linker_script
    );
    for image in &outputs.tasks {
        assert!(
            !image.rust.contains("SOPHRON_TABLE"),
            "task `{}`",
            image.name
        );
    }
}
