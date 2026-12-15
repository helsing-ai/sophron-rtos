// @relation(SPH-PORT-020, SPH-PORT-021, SPH-PORT-022, SPH-PORT-023, SPH-PORT-054, SPH-BLD-031, SPH-BLD-009, SPH-PORT-075, SPH-BLD-041, SPH-BLD-040, SPH-PORT-070, SPH-PORT-071, SPH-BLD-037, SPH-BLD-038, SPH-BLD-063, SPH-PROC-040, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the board family and board declarations, and of a manifest against them.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_build::{Catalogue, Manifest, generate, parse_board, parse_family, plan};
use std::path::Path;

const VALID: &str = include_str!("manifests/valid.toml");
const FAMILY: &str = include_str!("manifests/boards/test-v7m/test-v7m.toml");
const BOARD: &str = include_str!("manifests/boards/test-v7m/test-board.toml");

fn catalogue(boards: &[(&str, &str)]) -> Catalogue {
    Catalogue {
        family_name: String::from("test-v7m"),
        family: parse_family(FAMILY).expect("test family"),
        boards: boards
            .iter()
            .map(|(name, text)| {
                (
                    String::from(*name),
                    parse_board(text, "test-v7m").expect("test board"),
                )
            })
            .collect(),
    }
}

fn with_boards(names: &str) -> String {
    VALID.replacen(
        "boards = [\"test-board\"]",
        &format!("boards = [{names}]"),
        1,
    )
}

fn rule_errors(text: &str, catalogue: &Catalogue) -> Vec<String> {
    let errors = Manifest::parse(text, catalogue).expect_err("the manifest is invalid");
    errors.iter().map(ToString::to_string).collect()
}

/// @relation(SPH-PORT-020, SPH-PORT-021, scope=function, role=Verifies)
#[test]
fn each_declaration_in_the_repository_parses() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../boards");
    for family in std::fs::read_dir(&root).expect("boards directory") {
        let family = family.expect("entry").path();
        let name = family.file_name().unwrap().to_string_lossy().into_owned();
        let mut boards = Vec::new();
        for file in std::fs::read_dir(&family).expect("family directory") {
            let file = file.expect("entry").path();
            let stem = file.file_stem().unwrap().to_string_lossy().into_owned();
            if stem != name {
                boards.push(stem);
            }
        }
        let loaded = Catalogue::load(&root, &name, &boards);
        assert!(loaded.is_ok(), "{name}: {:?}", loaded.err());
    }
}

/// @relation(SPH-PORT-022, scope=function, role=Verifies)
#[test]
fn unknown_key_is_refused() {
    let family = parse_family(&format!("{FAMILY}\nextra = 1\n"));
    assert!(family.unwrap_err().contains("unknown field"));
    let board = parse_board(&BOARD.replacen("chip = ", "chips = ", 1), "test-v7m");
    assert!(board.unwrap_err().contains("unknown field"));
}

/// @relation(SPH-PROC-040, scope=function, role=Verifies)
#[test]
fn board_states_its_support_level_or_that_it_is_a_fixture() {
    let level = parse_board(&format!("support = 2\n{BOARD}"), "test-v7m").expect("a level");
    assert_eq!(level.support, Some(2));
    assert_eq!(level.support_target, None);
    assert!(!level.fixture);
    let aimed = parse_board(
        &format!("support = 2\nsupport_target = 3\n{BOARD}"),
        "test-v7m",
    )
    .expect("a level and a target");
    assert_eq!(aimed.support_target, Some(3));
    let fixture = parse_board(&format!("fixture = true\n{BOARD}"), "test-v7m").expect("a fixture");
    assert!(fixture.fixture);
    assert_eq!(fixture.support, None);
}

/// @relation(SPH-PORT-022, scope=function, role=Verifies)
#[test]
fn board_in_the_directory_of_another_family_is_refused() {
    let error = parse_board(BOARD, "other").expect_err("refused");
    assert!(error.contains("directory of family `other`"), "{error}");
}

/// @relation(SPH-PORT-022, scope=function, role=Verifies)
#[test]
fn missing_board_file_is_refused_with_its_path() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/manifests/boards");
    let errors =
        Catalogue::load(&root, "test-v7m", &[String::from("absent")]).expect_err("refused");
    assert!(errors[0].contains("absent.toml"), "{errors:?}");
}

/// @relation(SPH-PORT-023, scope=function, role=Verifies)
#[test]
fn region_plan_does_not_depend_on_the_boards() {
    let second = BOARD.replacen("chip = \"test\"", "chip = \"test-2\"", 1);
    let one = Manifest::parse(VALID, &catalogue(&[("test-board", BOARD)])).expect("one board");
    let two_text = with_boards("\"test-board\", \"second\"");
    let two = Manifest::parse(
        &two_text,
        &catalogue(&[("test-board", BOARD), ("second", &second)]),
    )
    .expect("two boards");
    assert_eq!(plan(&one), plan(&two));
    let (one, two) = (generate(&one).unwrap(), generate(&two).unwrap());
    assert_eq!(one.tasks, two.tasks, "the task images are the same files");
}

/// @relation(SPH-PORT-023, scope=function, role=Verifies)
#[test]
fn peripheral_at_another_base_on_one_board_is_refused() {
    let moved = BOARD.replacen("base = 0x40013000", "base = 0x40023000", 1);
    let text = with_boards("\"test-board\", \"moved\"");
    let errors = rule_errors(
        &text,
        &catalogue(&[("test-board", BOARD), ("moved", &moved)]),
    );
    assert!(
        errors
            .iter()
            .any(|error| error.contains("`spi1` is at another base or size on board `moved`")),
        "{errors:?}"
    );
}

/// @relation(SPH-PORT-021, SPH-PORT-023, scope=function, role=Verifies)
#[test]
fn board_without_the_task_areas_of_the_family_is_refused() {
    let small = BOARD.replacen("size = 0x00100000", "size = 0x00040000", 1);
    let text = with_boards("\"small\"");
    let errors = rule_errors(&text, &catalogue(&[("small", &small)]));
    assert!(
        errors
            .iter()
            .any(|error| error.contains("board `small`: the family area at 0x20000000")),
        "{errors:?}"
    );
}

/// @relation(SPH-PORT-021, SPH-PORT-023, scope=function, role=Verifies)
#[test]
fn board_with_fewer_regions_than_the_family_is_refused() {
    let few = BOARD.replacen("mpu_regions = 8", "mpu_regions = 4", 1);
    let errors = rule_errors(&with_boards("\"few\""), &catalogue(&[("few", &few)]));
    assert!(
        errors
            .iter()
            .any(|error| error.contains("board `few` has 4 regions; the family gives a task 8")),
        "{errors:?}"
    );
}

/// @relation(SPH-PORT-021, scope=function, role=Verifies)
#[test]
fn kernel_area_over_a_task_area_is_refused() {
    let clash = BOARD.replacen("base = 0x20080000", "base = 0x20070000", 1);
    let errors = rule_errors(&with_boards("\"clash\""), &catalogue(&[("clash", &clash)]));
    assert!(
        errors
            .iter()
            .any(|error| error.contains("overlaps a kernel area")),
        "{errors:?}"
    );
}

/// @relation(SPH-PORT-020, scope=function, role=Verifies)
#[test]
fn unsupported_instruction_set_is_refused() {
    let mut catalogue = catalogue(&[("test-board", BOARD)]);
    catalogue.family.instruction_set = String::from("riscv32imac");
    let errors = rule_errors(VALID, &catalogue);
    assert!(
        errors
            .iter()
            .any(|error| error.contains("is not supported")),
        "{errors:?}"
    );
}

/// @relation(SPH-PORT-020, scope=function, role=Verifies)
#[test]
fn unsupported_floating_point_abi_is_refused() {
    let mut catalogue = catalogue(&[("test-board", BOARD)]);
    catalogue.family.instruction_set = String::from("thumbv7m");
    catalogue.family.float_abi = String::from("hard");
    let errors = rule_errors(VALID, &catalogue);
    assert!(
        errors
            .iter()
            .any(|error| error.contains("floating-point ABI `hard`")
                && error.contains("is not supported")),
        "{errors:?}"
    );
}

/// @relation(SPH-PORT-025, scope=function, role=Verifies)
#[test]
fn architecture_layer_that_disagrees_with_the_family_is_refused() {
    for layer in ["armv7m", "armv8m-hf", "armv8m", "host"] {
        let board = BOARD.replacen(
            "architecture = \"armv7m-hf\"",
            &format!("architecture = \"{layer}\""),
            1,
        );
        let errors = rule_errors(VALID, &catalogue(&[("test-board", &board)]));
        assert!(
            errors.iter().any(|error| error.contains(&format!(
                "architecture layer `{layer}` of core 0 does not agree with instruction set `thumbv7em` and floating-point ABI `hard`"
            ))),
            "{layer}: {errors:?}"
        );
    }
}

/// @relation(SPH-PORT-025, scope=function, role=Verifies)
#[test]
fn soft_float_layer_agrees_with_a_soft_float_family() {
    let mut catalogue = catalogue(&[(
        "test-board",
        &BOARD.replacen(
            "architecture = \"armv7m-hf\"",
            "architecture = \"armv7m\"",
            1,
        ),
    )]);
    catalogue.family.float_abi = String::from("soft");
    Manifest::parse(VALID, &catalogue).expect("a soft-float layer on a soft-float family");
}

/// @relation(SPH-PORT-023, scope=function, role=Verifies)
#[test]
fn manifest_that_names_other_boards_than_the_catalogue_is_refused() {
    let text = with_boards("\"other\"");
    let errors = rule_errors(&text, &catalogue(&[("test-board", BOARD)]));
    assert!(
        errors
            .iter()
            .any(|error| error.contains("not those of the declarations")),
        "{errors:?}"
    );
}

/// @relation(SPH-PORT-021, scope=function, role=Verifies)
#[test]
fn peripheral_that_a_board_does_not_have_is_refused() {
    let text = VALID.replacen("name = \"spi1\"", "name = \"spi9\"", 1);
    let errors = rule_errors(&text, &catalogue(&[("test-board", BOARD)]));
    assert!(
        errors
            .iter()
            .any(|error| error.contains("`spi9` is not a peripheral of board `test-board`")),
        "{errors:?}"
    );
}

/// @relation(SPH-PORT-024, scope=function, role=Verifies)
#[test]
fn each_board_gets_a_kernel_image_with_its_own_areas() {
    let second = BOARD
        .replacen("chip = \"test\"", "chip = \"test-2\"", 1)
        .replacen("base = 0x08100000", "base = 0x08180000", 1);
    let text = with_boards("\"test-board\", \"second\"");
    let manifest = Manifest::parse(
        &text,
        &catalogue(&[("test-board", BOARD), ("second", &second)]),
    )
    .expect("two boards");
    let outputs = generate(&manifest).expect("outputs");
    let boards: Vec<_> = outputs
        .kernels
        .iter()
        .map(|kernel| (kernel.board.as_str(), kernel.chip.as_str()))
        .collect();
    assert_eq!(boards, [("test-board", "test"), ("second", "test-2")]);
    assert!(
        outputs.kernels[0]
            .linker_script
            .contains("FLASH : ORIGIN = 0x08100000, LENGTH = 0x00010000")
    );
    assert!(
        outputs.kernels[1]
            .linker_script
            .contains("FLASH : ORIGIN = 0x08180000, LENGTH = 0x00010000")
    );
    for kernel in &outputs.kernels {
        assert!(
            kernel
                .linker_script
                .contains("RAM   : ORIGIN = 0x20080000, LENGTH = 0x00010000")
        );
        assert!(kernel.linker_script.contains("KEEP(*(.sophron.table))"));
        assert!(kernel.linker_script.contains("KEEP(*(.sophron.vectors))"));
    }
}

/// @relation(SPH-PORT-024, scope=function, role=Verifies)
#[test]
fn host_family_has_no_kernel_image() {
    let board = BOARD.replacen("architecture = \"armv7m-hf\"", "architecture = \"host\"", 1);
    let mut catalogue = catalogue(&[("test-board", &board)]);
    catalogue.family.instruction_set = String::from("host");
    catalogue.family.float_abi = String::from("native");
    catalogue.family.region_rules = String::from("none");
    catalogue.family.task_regions = 0;
    let outputs = generate(&Manifest::parse(VALID, &catalogue).expect("valid")).expect("outputs");
    assert!(
        outputs.kernels.is_empty(),
        "the host port links one process"
    );
}

/// @relation(SPH-PORT-031, SPH-BLD-013, SPH-PORT-042, scope=function, role=Verifies)
#[test]
fn only_the_owner_of_a_peripheral_gets_its_handle() {
    let manifest = Manifest::parse(VALID, &catalogue(&[("test-board", BOARD)])).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let start_of = |name: &str| {
        outputs
            .tasks
            .iter()
            .find(|image| image.name == name)
            .map(|image| image.rust.clone())
            .expect("task image")
    };
    assert!(
        start_of("sensor")
            .contains("spi1: hs_sophron_task_rt::Region::from_start_code(0x40013000, 0x400),")
    );
    assert!(!start_of("client").contains("Region::from_start_code"));
}

/// @relation(SPH-STK-014, SPH-PORT-031, scope=function, role=Verifies)
#[test]
fn a_peripheral_region_is_writable_by_its_one_owner_only() {
    let manifest = Manifest::parse(VALID, &catalogue(&[("test-board", BOARD)])).expect("valid");
    let plan = plan(&manifest).expect("plan");
    let holders: Vec<&str> = manifest
        .tasks
        .iter()
        .zip(plan.tasks.iter())
        .filter(|(_, regions)| {
            regions
                .iter()
                .any(|region| region.label == "peripheral.spi1")
        })
        .map(|(task, _)| task.name.as_str())
        .collect();
    assert_eq!(
        holders,
        ["sensor"],
        "only the owner holds the device region"
    );

    let second_owner = VALID.replacen(
        "[[peripheral]]\nname = \"spi1\"\nowner = \"sensor\"",
        "[[peripheral]]\nname = \"spi1\"\nowner = \"sensor\"\n\n[[peripheral]]\nname = \"spi1\"\nowner = \"client\"",
        1,
    );
    assert_ne!(second_owner, VALID, "the fixture holds the peripheral");
    let errors = rule_errors(&second_owner, &catalogue(&[("test-board", BOARD)]));
    assert!(
        errors
            .iter()
            .any(|error| error.contains("the name `spi1` (peripheral) is used two times")),
        "{errors:?}"
    );
}

/// @relation(SPH-PORT-021, scope=function, role=Verifies)
#[test]
fn peripheral_without_an_interrupt_parses() {
    let board = BOARD.replacen("irq = ", "# irq = ", 1);
    let parsed = parse_board(&board, "test-v7m").expect("a peripheral with no interrupt");
    assert!(
        parsed
            .peripherals
            .iter()
            .any(|peripheral| peripheral.irq.is_none()),
        "{parsed:?}"
    );
}

/// The controlled pins and the safe-state stops of the test board.
const CONTROLLED: &str = r#"
[[controlled_pin]]
name = "servo"
port = "gpioe"
pin = 9
level = "low"
pull = "down"

[[controlled_pin]]
name = "brake"
port = "gpioe"
pin = 10
level = "high"
pull = "up"
"#;

/// @relation(SPH-PORT-054, SPH-BLD-031, scope=function, role=Verifies)
#[test]
fn the_kernel_build_gets_the_controlled_pins_and_the_stops_of_its_board() {
    let board = format!("safe_state_stops = [\"tim1\"]\n{BOARD}{CONTROLLED}");
    let catalogue = catalogue(&[("test-board", &board)]);
    let manifest = Manifest::parse(VALID, &catalogue).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let kernel = outputs.kernels.first().expect("one kernel");
    let text = &kernel.board_source;
    assert!(
        text.contains("chip::controlled_pin(\"gpioe\", 9, \"low\", \"down\")"),
        "{text}"
    );
    assert!(
        text.contains("chip::controlled_pin(\"gpioe\", 10, \"high\", \"up\")"),
        "{text}"
    );
    assert!(
        text.contains("the chip layer does not support controlled pin `brake`"),
        "{text}"
    );
    assert!(text.contains("chip::safe_state_stop(\"tim1\")"), "{text}");
    assert!(
        text.contains("the chip layer cannot stop peripheral `tim1` in the safe state"),
        "{text}"
    );
}

/// @relation(SPH-BLD-031, scope=function, role=Verifies)
#[test]
fn two_controlled_pins_on_one_pin_are_refused() {
    let doubled = format!("{BOARD}{CONTROLLED}",).replacen("pin = 10", "pin = 9", 1);
    let error = parse_board(&doubled, "test-v7m").expect_err("one pin, two entries");
    assert!(
        error.contains("controlled pins `servo` and `brake` name pin 9 of `gpioe`"),
        "{error}"
    );
}

/// @relation(SPH-PORT-054, scope=function, role=Verifies)
#[test]
fn a_board_with_no_controlled_pin_gives_empty_tables() {
    let catalogue = catalogue(&[("test-board", BOARD)]);
    let manifest = Manifest::parse(VALID, &catalogue).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let text = &outputs.kernels.first().expect("one kernel").board_source;
    assert!(
        text.contains("const SOPHRON_CONTROLLED_PINS: &[chip::ControlledPin] = &[\n];"),
        "{text}"
    );
    assert!(
        text.contains("const SOPHRON_SAFE_STATE_STOPS: &[chip::Stop] = &[\n];"),
        "{text}"
    );
}

/// An external oscillator of 16 MHz in crystal mode.
const OSCILLATOR: &str = "\n[oscillator]\nfrequency_hz = 16000000\nmode = \"crystal\"\n";

/// @relation(SPH-PORT-075, scope=function, role=Verifies)
#[test]
fn a_board_states_its_external_oscillator() {
    let board = parse_board(&format!("{BOARD}{OSCILLATOR}"), "test-v7m").expect("a board");
    let oscillator = board.oscillator.expect("an oscillator");
    assert_eq!(oscillator.frequency_hz, 16_000_000);
    assert_eq!(oscillator.mode, "crystal");
    let none = parse_board(BOARD, "test-v7m").expect("a board");
    assert_eq!(none.oscillator, None);
}

/// @relation(SPH-PORT-075, scope=function, role=Verifies)
#[test]
fn an_oscillator_mode_that_is_not_known_is_refused() {
    let text = format!("{BOARD}{OSCILLATOR}").replacen("\"crystal\"", "\"ceramic\"", 1);
    let error = parse_board(&text, "test-v7m").expect_err("an unknown mode");
    assert!(error.contains("ceramic"), "{error}");
    let zero = format!("{BOARD}{OSCILLATOR}").replacen("16000000", "0", 1);
    let error = parse_board(&zero, "test-v7m").expect_err("no frequency");
    assert!(error.contains("frequency"), "{error}");
}

/// @relation(SPH-BLD-041, scope=function, role=Verifies)
#[test]
fn the_kernel_build_gets_the_oscillator_and_checks_it_with_the_chip_layer() {
    let catalogue = catalogue(&[("test-board", &format!("{BOARD}{OSCILLATOR}"))]);
    let manifest = Manifest::parse(VALID, &catalogue).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let text = &outputs.kernels.first().expect("one kernel").board_source;
    assert!(
        text.contains("const SOPHRON_OSCILLATOR: Option<chip::Oscillator> = Some("),
        "{text}"
    );
    assert!(
        text.contains("chip::oscillator(16000000, \"crystal\")"),
        "{text}"
    );
    assert!(text.contains("board `test-board`"), "{text}");
}

/// Two fault pins: EOUT0 on pin 15 and EOUT1 on pin 16 of `pte`.
const FAULT_PINS: &str = "\n[[fault_pin]]\nsignal = \"eout0\"\nport = \"pte\"\npin = 15\n\n[[fault_pin]]\nsignal = \"eout1\"\nport = \"pte\"\npin = 16\n";

/// @relation(SPH-BLD-063, scope=function, role=Verifies)
#[test]
fn the_kernel_build_gets_each_fault_pin_as_data() {
    let catalogue = catalogue(&[("test-board", &format!("{BOARD}{FAULT_PINS}"))]);
    let manifest = Manifest::parse(VALID, &catalogue).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let text = &outputs.kernels.first().expect("one kernel").board_source;
    assert!(
        text.contains(
            "const SOPHRON_FAULT_PINS: &[(&str, &str, u8)] = &[\n    (\"eout0\", \"pte\", 15),\n    (\"eout1\", \"pte\", 16),\n];"
        ),
        "{text}"
    );
}

/// @relation(SPH-BLD-063, scope=function, role=Verifies)
#[test]
fn a_board_with_no_fault_pin_gives_an_empty_list() {
    let catalogue = catalogue(&[("test-board", BOARD)]);
    let manifest = Manifest::parse(VALID, &catalogue).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let text = &outputs.kernels.first().expect("one kernel").board_source;
    assert!(
        text.contains("const SOPHRON_FAULT_PINS: &[(&str, &str, u8)] = &[\n];"),
        "{text}"
    );
}

/// @relation(SPH-BLD-063, scope=function, role=Verifies)
#[test]
fn two_fault_pins_with_one_signal_or_one_pin_are_refused() {
    let one_signal = format!(
        "{BOARD}{}",
        FAULT_PINS.replacen("\"eout1\"", "\"eout0\"", 1)
    );
    let error = parse_board(&one_signal, "test-v7m").expect_err("one signal, two pins");
    assert!(
        error.contains("fault pins name signal `eout0` twice"),
        "{error}"
    );
    let one_pin = format!("{BOARD}{}", FAULT_PINS.replacen("pin = 16", "pin = 15", 1));
    let error = parse_board(&one_pin, "test-v7m").expect_err("one pin, two signals");
    assert!(
        error.contains("fault pins `eout0` and `eout1` name pin 15 of `pte`"),
        "{error}"
    );
}

/// A fault pin that a controlled pin, an output pin, a pin of a peripheral, the chip select of an SPI
/// device or the card detect switch of a peripheral also names is refused, and the same entry on
/// another pin is accepted.
/// @relation(SPH-BLD-063, scope=function, role=Verifies)
#[test]
fn a_fault_pin_with_a_second_function_is_refused() {
    for (other, owner) in [
        (
            "\n[[controlled_pin]]\nname = \"led\"\nport = \"pte\"\npin = 15\nlevel = \"low\"\npull = \"none\"\n",
            "controlled pin `led`",
        ),
        (
            "\n[[output_pin]]\nname = \"enable\"\nport = \"pte\"\npin = 15\nlevel = \"low\"\noutput = \"push-pull\"\n",
            "output pin `enable`",
        ),
        (
            "\n[[peripheral_pin]]\nperipheral = \"spi1\"\nport = \"pte\"\npin = 15\nfunction = 5\noutput = \"push-pull\"\n",
            "a pin of `spi1`",
        ),
        (
            "\n[[spi_device]]\nname = \"imu\"\nbus = \"spi1\"\nselect_port = \"pte\"\nselect_pin = 15\nmode = 0\nmax_hz = 1000000\n",
            "the chip select of `imu`",
        ),
        (
            "\n[[peripheral]]\nname = \"sdmmc\"\nbase = 0x40014000\nsize = 1024\ncard_detect_port = \"pte\"\ncard_detect_pin = 15\n",
            "the card detect switch of `sdmmc`",
        ),
    ] {
        let shared = format!("{BOARD}{FAULT_PINS}{other}");
        let error = parse_board(&shared, "test-v7m").expect_err(owner);
        assert!(
            error.contains(&format!(
                "fault pin `eout0` names pin 15 of `pte`, which is also {owner}"
            )),
            "{error}"
        );
        let apart = format!("{BOARD}{FAULT_PINS}{}", other.replacen("= 15", "= 14", 1));
        parse_board(&apart, "test-v7m").expect(owner);
    }
}

/// @relation(SPH-BLD-041, scope=function, role=Verifies)
#[test]
fn a_board_with_no_oscillator_gives_none() {
    let catalogue = catalogue(&[("test-board", BOARD)]);
    let manifest = Manifest::parse(VALID, &catalogue).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let text = &outputs.kernels.first().expect("one kernel").board_source;
    assert!(
        text.contains("const SOPHRON_OSCILLATOR: Option<chip::Oscillator> = None;"),
        "{text}"
    );
}

/// @relation(SPH-BLD-040, scope=function, role=Verifies)
#[test]
fn a_boot_block_first_board_puts_the_vector_table_after_the_metadata_record() {
    let first = BOARD.replacen(
        "mpu_regions = 8",
        "mpu_regions = 8\nboot_block_first = true",
        1,
    );
    let catalogue = catalogue(&[("test-board", &first)]);
    let manifest = Manifest::parse(VALID, &catalogue).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let script = &outputs.kernels.first().expect("one kernel").linker_script;
    let boot = script
        .find(".sophron.boot_block ORIGIN(FLASH) :")
        .expect("the boot block at the base");
    let meta = script
        .find(".sophron.meta ORIGIN(FLASH) + 0x400 :")
        .expect("the record at its offset");
    let vectors = script
        .find(".vectors ORIGIN(FLASH) + 0x800 :")
        .expect("the vectors after the record");
    assert!(boot < meta && meta < vectors, "{script}");
    assert!(
        script.contains("__sophron_vectors = ADDR(.vectors);"),
        "{script}"
    );
    assert!(
        script.contains("ASSERT(SIZEOF(.sophron.boot_block) <= 0x400"),
        "{script}"
    );
}

/// @relation(SPH-BLD-040, scope=function, role=Verifies)
#[test]
fn a_board_without_boot_block_first_keeps_the_vector_table_at_the_base() {
    let catalogue = catalogue(&[("test-board", BOARD)]);
    let manifest = Manifest::parse(VALID, &catalogue).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let script = &outputs.kernels.first().expect("one kernel").linker_script;
    assert!(script.contains(".vectors ORIGIN(FLASH) :"), "{script}");
    assert!(
        script.contains("__sophron_vectors = ADDR(.vectors);"),
        "{script}"
    );
}

/// The identity of the image of the test manifest.
const IMAGE: &str = "\n[image]\nname = \"test-image\"\nversion = \"1.2.3\"\nrevision = \"0123456789abcdef0123456789abcdef01234567\"\nsecurity_version = 7\n";

/// @relation(SPH-BLD-009, scope=function, role=Verifies)
#[test]
fn each_kernel_image_gets_the_image_metadata_record_of_its_board() {
    let text = VALID.replacen("[[task]]", &format!("{IMAGE}\n[[task]]"), 1);
    let catalogue = catalogue(&[("test-board", BOARD)]);
    let manifest = Manifest::parse(&text, &catalogue).expect("valid");
    let bytes = hs_sophron_build::image_meta_bytes(&manifest, "test-board").expect("a record");
    assert_eq!(&bytes[0..4], b"SPHM");
    assert_eq!(&bytes[4..6], &[1, 0], "format version 1");
    assert_eq!(&bytes[8..18], b"test-image");
    assert_eq!(&bytes[40..50], b"test-board");
    assert_eq!(&bytes[72..77], b"1.2.3");
    assert_eq!(
        &bytes[104..144],
        b"0123456789abcdef0123456789abcdef01234567"
    );
    assert_eq!(bytes[144..176], manifest.manifest_sha256);
    assert_eq!(
        &bytes[176..180],
        &7u32.to_le_bytes(),
        "the security version"
    );
    record_is_placed_at_its_offset(&manifest);
}

/// The kernel image of the board holds the record in its section, at its offset (SPH-BLD-009).
fn record_is_placed_at_its_offset(manifest: &Manifest) {
    let outputs = generate(manifest).expect("outputs");
    let kernel = outputs.kernels.first().expect("one kernel");
    assert!(
        kernel
            .board_source
            .contains("#[unsafe(link_section = \".sophron.meta\")]"),
        "{}",
        kernel.board_source
    );
    assert!(
        kernel
            .linker_script
            .contains(".sophron.meta ORIGIN(FLASH) + 0x400 :"),
        "{}",
        kernel.linker_script
    );
}

/// @relation(SPH-BLD-009, scope=function, role=Verifies)
#[test]
fn an_image_identity_with_no_security_version_or_one_out_of_range_is_refused() {
    let catalogue = catalogue(&[("test-board", BOARD)]);
    let missing = IMAGE.replace("security_version = 7\n", "");
    let negative = IMAGE.replace("security_version = 7", "security_version = -1");
    let wide = IMAGE.replace("security_version = 7", "security_version = 4294967296");
    for image in [missing, negative, wide] {
        let text = VALID.replacen(
            "[[task]]",
            &format!(
                "{image}
[[task]]"
            ),
            1,
        );
        assert!(Manifest::parse(&text, &catalogue).is_err(), "{image}");
    }
    let largest = IMAGE.replace("security_version = 7", "security_version = 4294967295");
    let text = VALID.replacen(
        "[[task]]",
        &format!(
            "{largest}
[[task]]"
        ),
        1,
    );
    let manifest = Manifest::parse(&text, &catalogue).expect("the largest u32 is valid");
    let bytes = hs_sophron_build::image_meta_bytes(&manifest, "test-board").expect("a record");
    assert_eq!(&bytes[176..180], &[0xFF; 4]);
}

/// @relation(SPH-BLD-009, scope=function, role=Verifies)
#[test]
fn an_image_revision_that_is_not_a_commit_is_refused() {
    let text = VALID.replacen(
        "[[task]]",
        &format!(
            "{}\n[[task]]",
            IMAGE.replacen("01234567\"", "0123456z\"", 1)
        ),
        1,
    );
    let catalogue = catalogue(&[("test-board", BOARD)]);
    let errors: Vec<String> = Manifest::parse(&text, &catalogue)
        .expect_err("not hexadecimal")
        .iter()
        .map(ToString::to_string)
        .collect();
    assert!(
        errors
            .iter()
            .any(|error| error
                .contains("the image revision is a git commit of 40 hexadecimal digits")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-032, scope=function, role=Verifies)
#[test]
fn the_boot_block_follows_the_image_metadata_record() {
    let manifest = Manifest::parse(VALID, &catalogue(&[("test-board", BOARD)])).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let script = &outputs.kernels[0].linker_script;
    let meta = script
        .find(".sophron.meta ORIGIN(FLASH)")
        .expect("the metadata record");
    let block = script
        .find(".sophron.boot_block : { KEEP(*(.sophron.boot_block))")
        .expect("the boot block");
    let text = script.find("  .text :").expect("the code");
    assert!(meta < block && block < text, "{script}");
    assert!(
        !script.contains("ASSERT"),
        "a board with no boot area has no limit"
    );
}

/// @relation(SPH-BLD-032, scope=function, role=Verifies)
#[test]
fn a_boot_area_limits_the_end_of_the_boot_block() {
    let board = BOARD.replacen("mpu_regions", "boot_area = 0x1000\nmpu_regions", 1);
    let manifest = Manifest::parse(VALID, &catalogue(&[("test-board", &board)])).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let script = &outputs.kernels[0].linker_script;
    assert!(
        script.contains(
            "ASSERT(ADDR(.sophron.boot_block) + SIZEOF(.sophron.boot_block) <= ORIGIN(FLASH) + 0x1000"
        ),
        "{script}"
    );
}

/// The board source of each kernel executable stops the build when the chip layer that the binary
/// names `chip` is not the chip layer of the board declaration (SPH-BLD-034).
/// @relation(SPH-BLD-034, scope=function, role=Verifies)
#[test]
fn the_board_source_checks_the_chip_layer_of_the_kernel_executable() {
    let manifest = Manifest::parse(VALID, &catalogue(&[("test-board", BOARD)])).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let source = &outputs.kernels[0].board_source;
    assert!(
        source.contains(
            "const _: () = if !hs_sophron_shim_core::same_name(chip::CHIP_NAME, \"test\")"
        ),
        "{source}"
    );
    assert!(
        source.contains("board `test-board` declares chip layer `test`"),
        "{source}"
    );
}

/// The kernel of a system of one core starts no other core, so its list of vector tables of other
/// cores is empty, and a kernel that does not read it still builds (SPH-MC-002).
/// @relation(SPH-MC-002, scope=function, role=Verifies)
#[test]
fn the_board_source_of_one_core_lists_no_vector_table_of_another_core() {
    let manifest = Manifest::parse(VALID, &catalogue(&[("test-board", BOARD)])).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let source = &outputs.kernels[0].board_source;
    assert!(
        source.contains("#[allow(dead_code, reason = \"a chip layer of one core starts no other core\")]\nconst SOPHRON_CORE_VECTORS: &[(u8, u32)] = &[];"),
        "{source}"
    );
}

/// The pins of SPI1 of the test board: SCK PA5, MISO PA6 and MOSI PA7, alternate function 5.
const SPI1_PINS: &str = "\n[[peripheral_pin]]\nperipheral = \"spi1\"\nport = \"gpioa\"\npin = 5\nfunction = 5\noutput = \"push-pull\"\n\n[[peripheral_pin]]\nperipheral = \"spi1\"\nport = \"gpioa\"\npin = 6\nfunction = 5\noutput = \"push-pull\"\n\n[[peripheral_pin]]\nperipheral = \"spi1\"\nport = \"gpioa\"\npin = 7\nfunction = 5\noutput = \"push-pull\"\n";

/// @relation(SPH-PORT-070, scope=function, role=Verifies)
#[test]
fn a_board_states_the_pins_of_its_peripherals() {
    let board = parse_board(&format!("{BOARD}{SPI1_PINS}"), "test-v7m").expect("a board");
    let pins = board.pins_of("spi1");
    assert_eq!(pins.len(), 3);
    assert_eq!(pins[0].port, "gpioa");
    assert_eq!(pins[0].pin, 5);
    assert_eq!(pins[0].function, 5);
    assert_eq!(pins[0].output, "push-pull");
    assert!(board.pins_of("spi2").is_empty());
}

/// @relation(SPH-BLD-037, scope=function, role=Verifies)
#[test]
fn a_pin_of_an_undeclared_peripheral_or_a_pin_named_twice_is_refused() {
    let unknown = format!("{BOARD}{}", SPI1_PINS.replace("\"spi1\"", "\"spi9\""));
    let error = parse_board(&unknown, "test-v7m").expect_err("an unknown peripheral");
    assert!(error.contains("`spi9`"), "{error}");
    let twice = format!("{BOARD}{SPI1_PINS}").replacen("pin = 6", "pin = 5", 1);
    let error = parse_board(&twice, "test-v7m").expect_err("one pin twice");
    assert!(error.contains("pin 5 of `gpioa`"), "{error}");
    let output = format!("{BOARD}{SPI1_PINS}").replacen("\"push-pull\"", "\"totem\"", 1);
    let error = parse_board(&output, "test-v7m").expect_err("an unknown output");
    assert!(error.contains("totem"), "{error}");
}

/// @relation(SPH-BLD-037, scope=function, role=Verifies)
#[test]
fn the_kernel_build_gets_the_pins_of_each_peripheral_and_checks_them_with_the_chip_layer() {
    let catalogue = catalogue(&[("test-board", &format!("{BOARD}{SPI1_PINS}"))]);
    let manifest = Manifest::parse(VALID, &catalogue).expect("valid");
    let text = generate(&manifest).expect("outputs").task_peripherals;
    assert!(
        text.contains("chip::board_pin(\"gpioa\", 5, 5, \"push-pull\")"),
        "{text}"
    );
    assert!(
        text.contains("chip::with_pins(peripheral, &SOPHRON_PINS_0)"),
        "{text}"
    );
    assert!(
        text.contains("the chip layer does not accept the pins of peripheral `spi1`"),
        "{text}"
    );
    assert!(
        text.contains("pin 5 of `gpioa`, a pin of peripheral `spi1`"),
        "{text}"
    );
}

/// @relation(SPH-BLD-037, scope=function, role=Verifies)
#[test]
fn a_peripheral_with_no_pins_gets_an_empty_list() {
    let catalogue = catalogue(&[("test-board", BOARD)]);
    let manifest = Manifest::parse(VALID, &catalogue).expect("valid");
    let text = generate(&manifest).expect("outputs").task_peripherals;
    assert!(
        text.contains("const SOPHRON_PINS_0: [chip::BoardPin; 0] = [\n];"),
        "{text}"
    );
}

/// @relation(SPH-BLD-037, scope=function, role=Verifies)
#[test]
fn boards_that_state_other_pins_for_a_peripheral_are_refused() {
    let other = format!("{BOARD}{SPI1_PINS}").replacen("pin = 7", "pin = 15", 1);
    let catalogue = catalogue(&[
        ("test-board", &format!("{BOARD}{SPI1_PINS}")),
        ("other-board", &other),
    ]);
    let errors = rule_errors(&with_boards("\"test-board\", \"other-board\""), &catalogue);
    assert!(
        errors
            .iter()
            .any(|error| error.contains("`spi1` has other pins on board `other-board`")),
        "{errors:?}"
    );
}

/// @relation(SPH-PORT-071, SPH-BLD-038, scope=function, role=Verifies)
#[test]
fn the_debug_safe_state_is_halt_unless_the_board_states_the_bootloader() {
    let halt = parse_board(BOARD, "test-v7m").expect("a board");
    assert_eq!(halt.debug_safe_state, None);
    let text = BOARD.replacen(
        "mpu_regions = 8",
        "mpu_regions = 8\ndebug_safe_state = \"bootloader\"",
        1,
    );
    let board = parse_board(&text, "test-v7m").expect("a board");
    assert_eq!(board.debug_safe_state.as_deref(), Some("bootloader"));
    let wrong = BOARD.replacen(
        "mpu_regions = 8",
        "mpu_regions = 8\ndebug_safe_state = \"reboot\"",
        1,
    );
    let error = parse_board(&wrong, "test-v7m").expect_err("an unknown end");
    assert!(error.contains("reboot"), "{error}");
}

/// @relation(SPH-BLD-038, scope=function, role=Verifies)
#[test]
fn the_kernel_build_gets_the_end_of_the_debug_safe_state() {
    let halt = catalogue(&[("test-board", BOARD)]);
    let manifest = Manifest::parse(VALID, &halt).expect("valid");
    let source = generate(&manifest).expect("outputs").kernels[0]
        .board_source
        .clone();
    assert!(
        source.contains("const SOPHRON_DEBUG_BOOTLOADER: bool = false;"),
        "{source}"
    );
    assert!(!source.contains("STARTS_ROM_BOOTLOADER"), "{source}");
    let text = BOARD.replacen(
        "mpu_regions = 8",
        "mpu_regions = 8\ndebug_safe_state = \"bootloader\"",
        1,
    );
    let bootloader = catalogue(&[("test-board", &text)]);
    let manifest = Manifest::parse(VALID, &bootloader).expect("valid");
    let source = generate(&manifest).expect("outputs").kernels[0]
        .board_source
        .clone();
    assert!(
        source.contains("const SOPHRON_DEBUG_BOOTLOADER: bool = true;"),
        "{source}"
    );
    assert!(
        source.contains("if !chip::STARTS_ROM_BOOTLOADER"),
        "{source}"
    );
    assert!(source.contains("board `test-board`"), "{source}");
}
