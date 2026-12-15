// @relation(SPH-PORT-028, SPH-PORT-029, SPH-BLD-015, SPH-BLD-016, SPH-BLD-017, SPH-BLD-021, SPH-BLD-022, SPH-BLD-025, SPH-BLD-026, SPH-BLD-027, SPH-BLD-028, SPH-SUP-011, SPH-PORT-041, SPH-PORT-042, SPH-BLD-042, SPH-BLD-046, SPH-BLD-058, SPH-PORT-104, SPH-BLD-061, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the devices of the board declarations, of the conflicts that stop the build, of the
//! timer bit, and of the handles of the start code.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_build::{Catalogue, Manifest, generate, parse_board, parse_family};

const VALID: &str = include_str!("manifests/valid.toml");
const FAMILY: &str = include_str!("manifests/boards/test-v7m/test-v7m.toml");
const BOARD: &str = include_str!("manifests/boards/test-v7m/test-board.toml");

/// A GPIO port for the chip selects, a chip select on it, and a device on each bus.
const DEVICES: &str = r#"
[[peripheral]]
name = "gpiod"
base = 0x58020C00
size = 0x400

[[peripheral]]
name = "i2c2"
base = 0x40005800
size = 0x400

[[spi_device]]
name = "imu"
bus = "spi1"
select_port = "gpiod"
select_pin = 9
mode = 3
max_hz = 8000000

[[i2c_device]]
name = "magnetometer"
bus = "i2c2"
address = 0x14
"#;

/// The manifest gives the chip-select port to the supervisor and the I2C bus to the sensor. The
/// sensor owns the SPI bus, and may send to the supervisor, which drives its chip select.
const OWNERS: &str = r#"
[[peripheral]]
name = "gpiod"
owner = "supervisor"

[[peripheral]]
name = "i2c2"
owner = "sensor"
"#;

fn catalogue_with(board: &str) -> Catalogue {
    Catalogue {
        family_name: String::from("test-v7m"),
        family: parse_family(FAMILY).expect("test family"),
        boards: vec![(
            String::from("test-board"),
            parse_board(board, "test-v7m").expect("test board"),
        )],
    }
}

fn parse(board: &str, manifest: &str) -> Result<Manifest, Vec<String>> {
    Manifest::parse(manifest, &catalogue_with(board))
        .map_err(|errors| errors.iter().map(ToString::to_string).collect())
}

fn board() -> String {
    format!("{BOARD}{DEVICES}")
}

/// The board with the devices but no SPI device, so that no chip select is on the GPIO port.
fn board_without_chip_select() -> String {
    let start = DEVICES.find("[[spi_device]]").expect("the SPI device");
    let end = DEVICES.find("[[i2c_device]]").expect("the I2C device");
    format!("{BOARD}{}{}", &DEVICES[..start], &DEVICES[end..])
}

fn manifest() -> String {
    let sends = VALID.replacen(
        "stack_bytes = 2048\nposts_to = [\"client\"]",
        "stack_bytes = 2048\nposts_to = [\"client\"]\nsends_to = [\"supervisor\"]",
        1,
    );
    assert_ne!(sends, VALID, "the fixture holds the sensor");
    format!("{sends}{OWNERS}")
}

fn start_of(manifest: &Manifest, task: &str) -> String {
    let outputs = generate(manifest).expect("outputs");
    outputs
        .tasks
        .iter()
        .find(|image| image.name == task)
        .map(|image| image.rust.clone())
        .expect("task image")
}

/// @relation(SPH-PORT-028, scope=function, role=Verifies)
#[test]
fn a_device_entry_has_the_keys_of_its_bus_only() {
    let mixed = board().replacen("address = 0x14", "address = 0x14\nselect_pin = 3", 1);
    let error = parse_board(&mixed, "test-v7m").expect_err("an I2C device has no chip select");
    assert!(error.contains("select_pin"), "{error}");
    let missing = board().replacen("mode = 3\n", "", 1);
    let error = parse_board(&missing, "test-v7m").expect_err("an SPI device has a clock mode");
    assert!(error.contains("mode"), "{error}");
}

/// @relation(SPH-BLD-015, scope=function, role=Verifies)
#[test]
fn the_owner_of_a_bus_gets_its_device_handles() {
    let manifest = parse(&board(), &manifest()).expect("valid");
    let sensor = start_of(&manifest, "sensor");
    assert!(
        sensor.contains(
            "imu: hs_sophron_task::SpiDeviceHandle::from_start_code(hs_sophron_task::TaskIndex(0), 0, 9, 3, 8000000),"
        ),
        "{sensor}"
    );
    assert!(
        sensor.contains("magnetometer: hs_sophron_task::I2cDeviceHandle::from_start_code(0x14),"),
        "{sensor}"
    );
    assert!(
        !start_of(&manifest, "supervisor").contains("DeviceHandle"),
        "only the owner of the bus gets the handle"
    );
}

/// @relation(SPH-BLD-015, SPH-PORT-040, scope=function, role=Verifies)
#[test]
fn the_owner_of_a_chip_select_port_gets_the_grant_for_the_bus_owner() {
    let manifest = parse(&board(), &manifest()).expect("valid");
    let supervisor = start_of(&manifest, "supervisor");
    assert!(
        supervisor.contains(
            "hs_sophron_task::PinGrant { port: 0, pin: 9, client: Some(hs_sophron_task::TaskIndex(1)), initial_high: true, output: hs_sophron_task::OutputType::PushPull },"
        ),
        "{supervisor}"
    );
    assert!(!start_of(&manifest, "sensor").contains("PinGrant"));
}

/// @relation(SPH-BLD-015, scope=function, role=Verifies)
#[test]
fn a_device_on_a_bus_or_port_that_the_board_does_not_declare_is_refused() {
    let unknown_bus = board().replacen("bus = \"spi1\"", "bus = \"spi7\"", 1);
    let errors = parse(&unknown_bus, &manifest()).expect_err("unknown bus");
    assert!(
        errors
            .iter()
            .any(|error| error.contains("does not declare bus `spi7`")),
        "{errors:?}"
    );
    let unknown_port = board().replacen("select_port = \"gpiod\"", "select_port = \"gpioz\"", 1);
    let errors = parse(&unknown_port, &manifest()).expect_err("unknown port");
    assert!(
        errors
            .iter()
            .any(|error| error.contains("chip-select port `gpioz`")),
        "{errors:?}"
    );
    let no_owner = manifest().replacen(
        "name = \"gpiod\"\nowner = \"supervisor\"\n",
        "name = \"spi2\"\nowner = \"client\"\n",
        1,
    );
    let errors = parse(&board(), &no_owner).expect_err("chip-select port without an owner");
    assert!(
        errors
            .iter()
            .any(|error| error.contains("gives chip-select port `gpiod` to no task")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-016, scope=function, role=Verifies)
#[test]
fn two_devices_with_one_chip_select_stop_the_build() {
    let second = format!(
        "{}\n[[spi_device]]\nname = \"barometer\"\nbus = \"spi2\"\nselect_port = \"gpiod\"\nselect_pin = 9\nmode = 3\nmax_hz = 5000000\n",
        board()
    );
    let errors = parse(&second, &manifest()).expect_err("one pin, two chip selects");
    assert!(
        errors.iter().any(|error| error
            .contains("pin 9 of `gpiod` is the chip select of `imu` and of `barometer`")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-016, scope=function, role=Verifies)
#[test]
fn two_devices_with_one_address_on_one_bus_stop_the_build() {
    let second = format!(
        "{}\n[[i2c_device]]\nname = \"compass\"\nbus = \"i2c2\"\naddress = 0x14\n",
        board()
    );
    let errors = parse(&second, &manifest()).expect_err("one address, two devices");
    assert!(
        errors.iter().any(|error| error
            .contains("address 0x14 on `i2c2` is the address of `magnetometer` and of `compass`")),
        "{errors:?}"
    );
    let other_bus = format!(
        "{}\n[[i2c_device]]\nname = \"compass\"\nbus = \"spi2\"\naddress = 0x14\n",
        board()
    );
    let manifest_text = format!(
        "{}\n[[peripheral]]\nname = \"spi2\"\nowner = \"sensor\"\n",
        manifest()
    );
    assert!(
        parse(&other_bus, &manifest_text).is_ok(),
        "the same address on another bus is no conflict"
    );
}

/// @relation(SPH-BLD-016, scope=function, role=Verifies)
#[test]
fn the_kernel_build_checks_each_chip_select_against_the_peripheral_pins() {
    let manifest = parse(&board(), &manifest()).expect("valid");
    let text = generate(&manifest).expect("outputs").task_peripherals;
    assert!(
        text.contains("chip::is_peripheral_pin(SOPHRON_TASK_PERIPHERALS, \"gpiod\", 9)"),
        "{text}"
    );
    assert!(
        text.contains(
            "pin 9 of `gpiod`, the chip select of `imu`, is a pin of a peripheral of a task"
        ),
        "{text}"
    );
}

/// @relation(SPH-BLD-017, scope=function, role=Verifies)
#[test]
fn each_task_gets_the_lowest_free_bit_for_its_timer() {
    let manifest = parse(BOARD, VALID).expect("valid");
    for task in &manifest.tasks {
        let bit = manifest.timer_bit(task).expect("a free bit");
        assert_ne!(bit, manifest.fault_bit);
        for irq in &manifest.irqs {
            let ours = irq.owner == task.name;
            assert!(!(ours && irq.bit == bit), "task `{}`", task.name);
        }
    }
    let sensor = start_of(&manifest, "sensor");
    let bit = manifest
        .timer_bit(manifest.task("sensor").unwrap())
        .unwrap();
    assert!(
        sensor.contains(&format!("start_word, task_main, 1 << {bit}, task_handles)")),
        "{sensor}"
    );
}

/// @relation(SPH-BLD-017, scope=function, role=Verifies)
#[test]
fn a_task_with_no_free_bit_is_refused() {
    let manifest = parse(BOARD, VALID).expect("valid");
    let sensor = manifest.task("sensor").unwrap().clone();
    let mut irqs = String::new();
    for bit in 0..31_u8 {
        if bit == manifest.fault_bit {
            continue;
        }
        irqs.push_str(&format!(
            "\n[[irq]]\nirq = {}\nowner = \"sensor\"\nbit = {bit}\n",
            100 + u32::from(bit)
        ));
    }
    let errors = parse(BOARD, &format!("{VALID}{irqs}")).expect_err("every bit is taken");
    assert!(
        errors.iter().any(|error| error.contains(&format!(
            "task `{}` has no free notification bit for its timer",
            sensor.name
        ))),
        "{errors:?}"
    );
}

/// @relation(SPH-PORT-041, SPH-PORT-042, scope=function, role=Verifies)
#[test]
fn the_start_code_creates_one_handle_for_each_owned_peripheral() {
    let manifest = parse(&board(), &manifest()).expect("valid");
    let sensor = start_of(&manifest, "sensor");
    assert!(
        sensor.contains("spi1: hs_sophron_task_rt::Region::from_start_code(0x40013000, 0x400),"),
        "{sensor}"
    );
    assert!(
        sensor.contains("i2c2: hs_sophron_task_rt::Region::from_start_code(0x40005800, 0x400),"),
        "{sensor}"
    );
    assert!(
        !sensor.contains("gpiod: hs_sophron_task_rt::Region"),
        "a peripheral of another task gets no handle"
    );
    let outputs = generate(&manifest).expect("outputs");
    assert!(
        outputs
            .declarations
            .contains("pub struct SensorPeripherals {"),
        "the declarations name the handle type"
    );
    assert!(
        !outputs.declarations.contains("from_start_code"),
        "the declarations do not create a handle"
    );
}

/// Two lines on one interrupt, and the line of the IMU data-ready output.
const LINES: &str = r#"
[[interrupt_line]]
name = "ready"
controller = "exti"
port = "gpioe"
pin = 4
edge = "rising"
irq = 10

[[interrupt_line]]
name = "button"
controller = "exti"
port = "gpioe"
pin = 11
edge = "falling"
irq = 40

[[interrupt_line]]
name = "door"
controller = "exti"
port = "gpioe"
pin = 12
edge = "both"
irq = 40
"#;

fn with_lines(owners: &str) -> String {
    format!("{VALID}{owners}")
}

/// @relation(SPH-PORT-029, scope=function, role=Verifies)
#[test]
fn an_interrupt_line_entry_holds_its_controller_pin_edge_and_interrupt() {
    let board = parse_board(&format!("{BOARD}{LINES}"), "test-v7m").expect("valid lines");
    let ready = board.interrupt_line("ready").expect("declared");
    assert_eq!(
        (
            ready.controller.as_str(),
            ready.port.as_str(),
            ready.pin,
            ready.edge.as_str(),
            ready.irq
        ),
        ("exti", "gpioe", 4, "rising", 10)
    );
    let unknown = format!("{BOARD}{LINES}").replacen(
        "irq = 10",
        "irq = 10
level = 1",
        1,
    );
    assert!(
        parse_board(&unknown, "test-v7m").is_err(),
        "an unknown key is refused"
    );
}

/// @relation(SPH-BLD-021, scope=function, role=Verifies)
#[test]
fn the_kernel_build_gets_the_setting_of_each_owned_line() {
    let manifest = parse(
        &format!("{BOARD}{LINES}"),
        &with_lines("[[irq]]\nirq = 10\nowner = \"client\"\nbit = 2\n\n[[interrupt_line]]\nname = \"ready\"\nowner = \"client\"\nbit = 2\n"),
    )
    .expect("valid");
    let text = generate(&manifest).expect("outputs").task_peripherals;
    assert!(
        text.contains("chip::interrupt_line(\"exti\", \"gpioe\", 4, \"rising\", 10)"),
        "{text}"
    );
    assert!(
        text.contains(
            "pin 4 of `gpioe`, interrupt line `ready`, is a pin of a peripheral of a task"
        ),
        "{text}"
    );
}

/// @relation(SPH-BLD-021, scope=function, role=Verifies)
#[test]
fn a_line_must_be_an_interrupt_of_its_owner_in_the_manifest() {
    let errors = parse(
        &format!("{BOARD}{LINES}"),
        &with_lines("[[interrupt_line]]\nname = \"ready\"\nowner = \"client\"\nbit = 2\n"),
    )
    .expect_err("no interrupt 10");
    assert!(
        errors
            .iter()
            .any(|error| error.contains("needs interrupt 10 with owner `client` and bit 2")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-021, scope=function, role=Verifies)
#[test]
fn two_lines_of_one_interrupt_for_two_tasks_stop_the_build() {
    let owners = "[[irq]]\nirq = 40\nowner = \"client\"\nbit = 2\n\n[[interrupt_line]]\nname = \"button\"\nowner = \"client\"\nbit = 2\n\n[[interrupt_line]]\nname = \"door\"\nowner = \"sensor\"\nbit = 2\n";
    let errors = parse(&format!("{BOARD}{LINES}"), &with_lines(owners)).expect_err("two owners");
    assert!(
        errors.iter().any(|error| error.contains(
            "lines `button` and `door` share interrupt 40 but belong to `client` and `sensor`"
        )),
        "{errors:?}"
    );
    let one_owner = owners.replacen(
        "name = \"door\"\nowner = \"sensor\"",
        "name = \"door\"\nowner = \"client\"",
        1,
    );
    let result = parse(&format!("{BOARD}{LINES}"), &with_lines(&one_owner));
    assert!(
        result.is_ok(),
        "one owner of both lines is valid: {result:?}"
    );
}

/// @relation(SPH-BLD-021, scope=function, role=Verifies)
#[test]
fn a_line_on_a_chip_select_stops_the_build() {
    let board = format!("{}{LINES}", board())
        .replacen("pin = 4\nedge", "pin = 9\nedge", 1)
        .replacen("port = \"gpioe\"\npin = 9", "port = \"gpiod\"\npin = 9", 1);
    let manifest_text = format!(
        "{}[[irq]]\nirq = 10\nowner = \"client\"\nbit = 2\n\n[[interrupt_line]]\nname = \"ready\"\nowner = \"client\"\nbit = 2\n",
        manifest()
    );
    let errors = parse(&board, &manifest_text).expect_err("PD9 is the chip select of the IMU");
    assert!(
        errors.iter().any(|error| error
            .contains("pin 9 of `gpiod` is interrupt line `ready` and the chip select of `imu`")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-016, scope=function, role=Verifies)
#[test]
fn a_grant_to_a_client_that_may_not_send_to_the_driver_stops_the_build() {
    // The client owns the chip-select port, and the sensor owns the bus. The sensor is a safety task
    // and may not send to the QM client, so its chip select cannot be granted to it.
    let to_client = manifest().replacen(
        "name = \"gpiod\"\nowner = \"supervisor\"",
        "name = \"gpiod\"\nowner = \"client\"",
        1,
    );
    let errors = parse(&board(), &to_client).expect_err("the sensor may not send to the client");
    assert!(
        errors.iter().any(|error| error.contains(
            "the chip select of `imu` is granted to `sensor`, which may not send to `client`"
        )),
        "{errors:?}"
    );
}

const BUFFER: &str =
    "\n[[dma_buffer]]\nname = \"frames\"\nowner = \"client\"\nbytes = 1500\nmaster = \"eth\"\n";

/// @relation(SPH-BLD-018, SPH-PORT-043, scope=function, role=Verifies)
#[test]
fn a_dma_buffer_is_a_shared_region_of_its_owner_in_the_task_data_area() {
    let manifest = parse(BOARD, &format!("{VALID}{BUFFER}")).expect("valid");
    let planned = hs_sophron_build::plan(&manifest).expect("plan fits");
    let client = manifest.task_index("client").expect("client");
    let region = planned.tasks[client]
        .iter()
        .find(|region| region.label == "dma.frames")
        .expect("the buffer is a region of its owner");
    assert_eq!(region.size, 2048, "1500 bytes in a power-of-two region");
    assert_eq!(
        region.attributes,
        hs_sophron_table::REGION_READ
            | hs_sophron_table::REGION_WRITE
            | hs_sophron_table::REGION_SHARED
    );
    assert!(
        region.base >= manifest.target.ram_base
            && region.base + region.size <= manifest.target.ram_base + manifest.target.ram_size,
        "inside the task data area"
    );
    for (index, regions) in planned.tasks.iter().enumerate() {
        if index != client {
            assert!(
                regions.iter().all(|other| other.label != "dma.frames"),
                "no other task holds the buffer"
            );
        }
    }
    let client_start = start_of(&manifest, "client");
    assert!(
        client_start.contains(&format!(
            "frames: hs_sophron_task_rt::DmaBuffer::from_start_code(0x{:08x}, 0x800, 0),",
            region.base
        )),
        "{client_start}"
    );
}

/// @relation(SPH-BLD-018, scope=function, role=Verifies)
#[test]
fn a_dma_buffer_for_a_master_that_does_not_reach_task_data_is_refused() {
    let errors = parse(
        BOARD,
        &format!("{VALID}{}", BUFFER.replacen("\"eth\"", "\"bdma\"", 1)),
    )
    .expect_err("the family declares no bdma");
    assert!(
        errors.iter().any(|error| error.contains(
            "DMA buffer `frames`: the family declares no bus master `bdma` for the task data area"
        )),
        "{errors:?}"
    );
    let too_big = BUFFER.replacen("bytes = 1500", "bytes = 1048576", 1);
    let manifest = parse(BOARD, &format!("{VALID}{too_big}")).expect("parses");
    let planned = hs_sophron_build::plan(&manifest).expect_err("the area cannot hold it");
    assert!(
        planned
            .iter()
            .any(|error| error.contains("dma.frames") && error.contains("does not fit")),
        "{planned:?}"
    );
}

/// The bytes of the static `SOPHRON_DMA_BUFFERS` in a board source.
fn dma_list_of(source: &str) -> Vec<u8> {
    let start = source
        .find("#[unsafe(link_section = \".sophron.dma\")]\npub static SOPHRON_DMA_BUFFERS: [u8; ")
        .expect("the list is a static in its own section");
    let body = &source[start..];
    let open = body.find("= [").expect("an array") + 3;
    let close = body[open..].find("];").expect("the end of the array") + open;
    body[open..close]
        .split(',')
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| u8::from_str_radix(text.trim_start_matches("0x"), 16).expect("a byte"))
        .collect()
}

/// @relation(SPH-BLD-042, scope=function, role=Verifies)
#[test]
fn the_kernel_build_gets_the_dma_buffers_of_each_bus_master() {
    let manifest = parse(BOARD, &format!("{VALID}{BUFFER}")).expect("valid");
    let planned = hs_sophron_build::plan(&manifest).expect("plan fits");
    let client = manifest.task_index("client").expect("client");
    let region = planned.tasks[client]
        .iter()
        .find(|region| region.label == "dma.frames")
        .expect("the buffer is a region of its owner");
    let outputs = generate(&manifest).expect("outputs");
    let text = &outputs.kernels.first().expect("one kernel").board_source;
    assert!(
        text.contains("#[used]\n#[unsafe(no_mangle)]\n#[unsafe(link_section = \".sophron.dma\")]")
    );
    let mut expected = vec![0u8; hs_sophron_table::dma_len(1)];
    hs_sophron_table::encode_dma(&[("eth", region.base, 0x800)], &mut expected).expect("encodes");
    assert_eq!(dma_list_of(text), expected);
    let without = generate(&parse(BOARD, VALID).expect("valid")).expect("outputs");
    let text = &without.kernels.first().expect("one kernel").board_source;
    assert_eq!(dma_list_of(text), b"SPHD\x01\x00\x00\x00");
}

/// @relation(SPH-BLD-042, scope=function, role=Verifies)
#[test]
fn the_kernel_linker_script_keeps_the_dma_buffer_list() {
    let outputs = generate(&parse(BOARD, VALID).expect("valid")).expect("outputs");
    let script = &outputs.kernels.first().expect("one kernel").linker_script;
    assert!(
        script.contains(
            "  .sophron.dma : ALIGN(4) { KEEP(*(.sophron.dma)) . = ALIGN(16); } > FLASH\n"
        ),
        "{script}"
    );
}

/// @relation(SPH-BLD-042, scope=function, role=Verifies)
#[test]
fn a_bus_master_name_that_the_list_cannot_hold_is_refused() {
    let family = FAMILY.replacen(
        "dma_masters = [\"dma1\", \"eth\"]",
        "dma_masters = [\"dma1\", \"eth\", \"a_name_of_17_bytes\"]",
        1,
    );
    assert_ne!(family, FAMILY);
    let long = BUFFER.replacen("master = \"eth\"", "master = \"a_name_of_17_bytes\"", 1);
    let catalogue = Catalogue {
        family_name: String::from("test-v7m"),
        family: parse_family(&family).expect("family"),
        boards: vec![(
            String::from("test-board"),
            parse_board(BOARD, "test-v7m").expect("board"),
        )],
    };
    let errors = Manifest::parse(&format!("{VALID}{long}"), &catalogue).expect_err("refused");
    assert!(
        errors.iter().any(|error| error
            .to_string()
            .contains("`a_name_of_17_bytes` is not 1 to 16 bytes")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-046, scope=function, role=Verifies)
#[test]
fn the_kernel_build_checks_the_dma_isolation_of_the_board_against_the_chip_layer() {
    for (key, claim, test) in [("", false, ""), ("dma_isolation = true\n", true, "!")] {
        let board = BOARD.replacen("mpu_regions = 8\n", &format!("mpu_regions = 8\n{key}"), 1);
        let outputs = generate(&parse(&board, VALID).expect("valid")).expect("outputs");
        let text = &outputs.kernels.first().expect("one kernel").board_source;
        assert!(
            text.contains(&format!(
                "const _: () = if {test}chip::DMA_ISOLATION {{\n    panic!(\"board `test-board` declares dma_isolation = {claim}, and its chip layer claims otherwise\")\n}};"
            )),
            "{text}"
        );
    }
}

/// A DMA engine of the board, owned by the supervisor, and a buffer of the client for it.
const ENGINE_BOARD: &str = "\n[[peripheral]]\nname = \"dma1\"\nbase = 0x40020000\nsize = 0x1000\nbus_master = \"engine\"\n";
const ENGINE_MANIFEST: &str = "\n[[peripheral]]\nname = \"dma1\"\nowner = \"supervisor\"\n\n[[dma_buffer]]\nname = \"frames\"\nowner = \"client\"\nbytes = 1500\nmaster = \"dma1\"\n";

/// @relation(SPH-BLD-019, scope=function, role=Verifies)
#[test]
fn the_owner_of_a_dma_engine_gets_the_buffers_of_its_clients() {
    let board = format!("{BOARD}{ENGINE_BOARD}");
    let manifest = parse(&board, &format!("{VALID}{ENGINE_MANIFEST}")).expect("valid");
    let planned = hs_sophron_build::plan(&manifest).expect("plan fits");
    let client = manifest.task_index("client").expect("client");
    let region = planned.tasks[client]
        .iter()
        .find(|region| region.label == "dma.frames")
        .expect("the buffer");
    let supervisor = start_of(&manifest, "supervisor");
    assert!(
        supervisor.contains(&format!(
            "hs_sophron_task::DmaGrant {{ index: 0, client: hs_sophron_task::TaskIndex({client}), base: 0x{:08x}, size: 0x800 }},",
            region.base
        )),
        "{supervisor}"
    );
    assert!(
        !start_of(&manifest, "client").contains("DmaGrant"),
        "only the owner of the engine gets the table"
    );
    assert!(
        start_of(&manifest, "client").contains("DmaBuffer::from_start_code("),
        "the client gets its buffer handle"
    );
}

/// @relation(SPH-BLD-020, SPH-PORT-045, scope=function, role=Verifies)
#[test]
fn the_region_report_records_each_owner_of_a_bus_master() {
    let board = format!("{BOARD}{ENGINE_BOARD}");
    let manifest = parse(&board, &format!("{VALID}{ENGINE_MANIFEST}")).expect("valid");
    let report = generate(&manifest).expect("outputs").region_report;
    assert!(report.contains("bus master\towner\tkind"), "{report}");
    assert!(report.contains("dma1\tsupervisor\tengine"), "{report}");
}

/// A DMA engine whose owner holds each of its buffers is a bus master of that owner (SPH-PORT-045),
/// and an engine whose buffers belong to other tasks is served by a DMA task (SPH-PORT-044). An
/// engine with buffers of its owner and of another task stops the build, and the message names the
/// engine and both tasks.
/// @relation(SPH-BLD-061, SPH-PORT-045, scope=function, role=Verifies)
#[test]
fn a_dma_engine_serves_its_owner_alone_or_its_clients() {
    let board = format!("{BOARD}{ENGINE_BOARD}");
    let own = ENGINE_MANIFEST.replacen("owner = \"client\"", "owner = \"supervisor\"", 1);
    assert_ne!(
        own, ENGINE_MANIFEST,
        "the fixture holds the buffer of the client"
    );
    let owner_alone = parse(&board, &format!("{VALID}{own}"));
    assert!(
        owner_alone.is_ok(),
        "the owner holds each buffer: {owner_alone:?}"
    );
    let clients = parse(&board, &format!("{VALID}{ENGINE_MANIFEST}"));
    assert!(clients.is_ok(), "a DMA task serves its client: {clients:?}");
    let second = "\n[[dma_buffer]]\nname = \"samples\"\nowner = \"supervisor\"\nbytes = 256\nmaster = \"dma1\"\n";
    let errors = parse(&board, &format!("{VALID}{ENGINE_MANIFEST}{second}"))
        .expect_err("the owner and a client hold buffers of the engine");
    assert!(
        errors.iter().any(|error| error.contains(
            "DMA engine `dma1` serves buffers of its owner `supervisor` and of `client`"
        )),
        "{errors:?}"
    );
}

/// @relation(SPH-PORT-045, scope=function, role=Verifies)
#[test]
fn a_buffer_of_a_peripheral_that_moves_its_own_data_belongs_to_its_owner() {
    let board = format!(
        "{BOARD}\n[[peripheral]]\nname = \"eth\"\nbase = 0x40028000\nsize = 0x2000\nbus_master = \"own\"\n"
    );
    let owner = "\n[[peripheral]]\nname = \"eth\"\nowner = \"sensor\"\n";
    let errors =
        parse(&board, &format!("{VALID}{owner}{BUFFER}")).expect_err("client is not the owner");
    assert!(
        errors.iter().any(|error| error.contains(
            "DMA buffer `frames` is for `eth`, which moves its own data: the buffer shall belong to `sensor`"
        )),
        "{errors:?}"
    );
    let own_buffer = BUFFER.replacen("owner = \"client\"", "owner = \"sensor\"", 1);
    let result = parse(&board, &format!("{VALID}{owner}{own_buffer}"));
    assert!(
        result.is_ok(),
        "the owner of the peripheral holds the buffer: {result:?}"
    );
}

/// A USB peripheral of the board, with its VBUS sensing.
fn usb_board(vbus_detect: &str) -> String {
    format!(
        "{BOARD}\n[[peripheral]]\nname = \"usb2\"\nbase = 0x40080000\nsize = 0x40000\nirq = 101\n{vbus_detect}"
    )
}

fn usb_manifest() -> String {
    format!("{VALID}\n[[peripheral]]\nname = \"usb2\"\nowner = \"client\"\n")
}

/// @relation(SPH-BLD-022, scope=function, role=Verifies)
#[test]
fn the_owner_of_a_usb_peripheral_gets_its_vbus_sensing() {
    for (value, flag) in [("0", "false"), ("1", "true")] {
        let board = usb_board(&format!("vbus_detect = {value}\n"));
        let manifest = parse(&board, &usb_manifest()).expect("valid");
        let client = start_of(&manifest, "client");
        assert!(
            client.contains(&format!("usb2_vbus_detect: {flag},")),
            "{client}"
        );
        assert!(
            !start_of(&manifest, "sensor").contains("vbus_detect"),
            "only the owner gets the value"
        );
        let kernel = generate(&manifest).expect("outputs").task_peripherals;
        assert!(
            kernel.contains(&format!("chip::with_vbus_detect(peripheral, Some({flag}))")),
            "{kernel}"
        );
    }
}

/// @relation(SPH-BLD-022, scope=function, role=Verifies)
#[test]
fn the_chip_layer_checks_which_peripherals_state_vbus_sensing() {
    let board = usb_board("");
    let manifest = parse(&board, &usb_manifest()).expect("the chip layer decides");
    let kernel = generate(&manifest).expect("outputs").task_peripherals;
    assert!(
        kernel.contains("chip::with_vbus_detect(peripheral, None)"),
        "{kernel}"
    );
    assert!(
        kernel.contains(
            "peripheral `usb2` states `vbus_detect` and is not a USB peripheral, or is a USB peripheral and does not state it"
        ),
        "{kernel}"
    );
}

/// @relation(SPH-BLD-022, scope=function, role=Verifies)
#[test]
fn a_vbus_sensing_value_other_than_0_or_1_stops_the_build() {
    for value in ["2", "\"yes\"", "true"] {
        let board = usb_board(&format!("vbus_detect = {value}\n"));
        let error = parse_board(&board, "test-v7m").expect_err("0 or 1 only");
        assert!(error.contains("vbus_detect"), "{value}: {error}");
    }
    let board = usb_board("vbus_detect = 2\n");
    let error = parse_board(&board, "test-v7m").expect_err("0 or 1 only");
    assert!(
        error.contains("peripheral `usb2` states `vbus_detect = 2`; the value is 0 or 1"),
        "{error}"
    );
}

/// @relation(SPH-BLD-022, SPH-PORT-023, scope=function, role=Verifies)
#[test]
fn boards_that_differ_in_vbus_sensing_stop_the_build() {
    let sensing = usb_board("vbus_detect = 1\n");
    let without = usb_board("vbus_detect = 0\n");
    let catalogue = Catalogue {
        family_name: String::from("test-v7m"),
        family: parse_family(FAMILY).expect("test family"),
        boards: vec![
            (
                String::from("test-board"),
                parse_board(&sensing, "test-v7m").expect("board"),
            ),
            (
                String::from("second"),
                parse_board(&without, "test-v7m").expect("board"),
            ),
        ],
    };
    let text = usb_manifest().replacen(
        "boards = [\"test-board\"]",
        "boards = [\"test-board\", \"second\"]",
        1,
    );
    let errors: Vec<String> = Manifest::parse(&text, &catalogue)
        .expect_err("one task image serves each board")
        .iter()
        .map(ToString::to_string)
        .collect();
    assert!(
        errors
            .iter()
            .any(|error| error.contains("`usb2` has another `vbus_detect` on board `second`")),
        "{errors:?}"
    );
}

/// A card controller of the board, with a card detect switch on pin 8 of `gpiob` when `detect` is
/// true.
fn card_board(detect: &str) -> String {
    format!(
        "{BOARD}\n[[peripheral]]\nname = \"gpiob\"\nbase = 0x58020400\nsize = 0x400\n\n[[peripheral]]\nname = \"sdmmc1\"\nbase = 0x52007000\nsize = 0x1000\nirq = 49\nbus_master = \"own\"\n{detect}"
    )
}

fn card_manifest() -> String {
    format!("{VALID}\n[[peripheral]]\nname = \"sdmmc1\"\nowner = \"client\"\n")
}

const DETECT: &str = "card_detect_port = \"gpiob\"\ncard_detect_pin = 8\n";

/// @relation(SPH-BLD-025, scope=function, role=Verifies)
#[test]
fn the_owner_of_a_card_controller_gets_its_card_detect_pin_read_only() {
    let manifest = parse(&card_board(DETECT), &card_manifest()).expect("valid");
    let client = start_of(&manifest, "client");
    assert!(
        client.contains(
            "sdmmc1_card_detect: (hs_sophron_task_rt::Region::from_start_code(0x58020400, 0x400), 8),"
        ),
        "{client}"
    );
    let regions = hs_sophron_build::plan(&manifest).expect("plan");
    let client_index = manifest.task_index("client").expect("client");
    let port = regions.tasks[client_index]
        .iter()
        .find(|region| region.label == "card_detect.sdmmc1")
        .expect("a region of the port");
    assert_eq!(port.base, 0x5802_0400);
    assert_eq!(
        port.attributes,
        hs_sophron_table::REGION_READ | hs_sophron_table::REGION_DEVICE,
        "no write access"
    );
    let kernel = generate(&manifest).expect("outputs").task_peripherals;
    assert!(
        kernel.contains("chip::with_card_detect(peripheral, Some((\"gpiob\", 8)))"),
        "{kernel}"
    );
    let without = parse(&card_board(""), &card_manifest()).expect("valid");
    let client = start_of(&without, "client");
    assert!(!client.contains("card_detect"), "{client}");
    let kernel = generate(&without).expect("outputs").task_peripherals;
    assert!(
        kernel.contains("chip::with_card_detect(peripheral, None)"),
        "{kernel}"
    );
}

/// @relation(SPH-BLD-025, scope=function, role=Verifies)
#[test]
fn a_card_detect_switch_that_breaks_its_rules_stops_the_build() {
    let half = card_board("card_detect_port = \"gpiob\"\n");
    let error = parse_board(&half, "test-v7m").expect_err("both keys");
    assert!(
        error.contains("peripheral `sdmmc1` states `card_detect_port` without `card_detect_pin`"),
        "{error}"
    );
    let not_port = card_board("card_detect_port = \"spi2\"\ncard_detect_pin = 8\n");
    let errors = parse(&not_port, &card_manifest()).expect_err("a GPIO port");
    assert!(
        errors.iter().any(|error| error
            .contains("the card detect port `spi2` of `sdmmc1` is not a GPIO port of the board")),
        "{errors:?}"
    );
    let owned = format!(
        "{}\n[[peripheral]]\nname = \"gpiob\"\nowner = \"supervisor\"\n",
        card_manifest()
    );
    let errors = parse(&card_board(DETECT), &owned).expect_err("the port has no owner");
    assert!(
        errors.iter().any(|error| error
            .contains("the card detect port `gpiob` of `sdmmc1` belongs to task `supervisor`")),
        "{errors:?}"
    );
}

/// A pin number has no fixed bound in the build tool: the chip layer gives the number of pins of
/// each GPIO peripheral, and the kernel build checks each pin against it (SPH-BLD-033).
/// @relation(SPH-BLD-033, scope=function, role=Verifies)
#[test]
fn a_pin_is_checked_against_the_pin_count_of_its_bank() {
    let high = card_board("card_detect_port = \"gpiob\"\ncard_detect_pin = 40\n");
    let manifest = parse(&high, &card_manifest()).expect("the build tool takes pin 40");
    let text = generate(&manifest).expect("outputs").task_peripherals;
    assert!(
        text.contains("chip::pin_count(\"gpiob\")") && text.contains(" <= 40"),
        "{text}"
    );
}

/// @relation(SPH-BLD-026, SPH-SUP-011, scope=function, role=Verifies)
#[test]
fn the_owner_of_a_port_holds_each_pin_but_the_chip_selects_and_peripheral_pins() {
    let manifest = parse(&board(), &manifest()).expect("valid");
    let text = generate(&manifest).expect("outputs").task_peripherals;
    // PD9 is the chip select of the IMU; the chip layer gives the pins of the peripherals.
    assert!(
        text.contains(
            "!(chip::port_pins(SOPHRON_TASK_PERIPHERALS, &[true; 3], \"gpiod\") | 0x200),"
        ),
        "{text}"
    );
    assert!(
        text.contains("const SOPHRON_HELD_PINS: [u64; 3] = [\n    0,\n    !(chip::port_pins"),
        "the bus holds no pin: {text}"
    );
    assert!(
        text.contains("const SOPHRON_RESTART_RESETS: [&[u8]; 3] = [\n    &[1],\n    &[0, 2],"),
        "a restart of the owner puts back its port, though it drives a chip select: {text}"
    );
}

/// @relation(SPH-BLD-026, scope=function, role=Verifies)
#[test]
fn a_port_with_no_chip_select_and_no_line_holds_each_pin_but_the_peripheral_pins() {
    let start = DEVICES.find("[[spi_device]]").expect("the SPI device");
    let end = DEVICES.find("[[i2c_device]]").expect("the I2C device");
    let board = format!("{BOARD}{}{}", &DEVICES[..start], &DEVICES[end..]);
    let manifest = parse(&board, &manifest()).expect("valid");
    let text = generate(&manifest).expect("outputs").task_peripherals;
    assert!(
        text.contains("    !chip::port_pins(SOPHRON_TASK_PERIPHERALS, &[true; 3], \"gpiod\"),\n"),
        "{text}"
    );
    assert!(
        !text.contains("| 0x0)"),
        "no operation without effect: {text}"
    );
}

/// @relation(SPH-BLD-027, scope=function, role=Verifies)
#[test]
fn a_qm_port_with_a_pin_of_a_safety_task_stops_a_port_isolated_build() {
    // The client (QM) owns the port; the sensor (safety) owns the I2C bus. The board has no chip
    // select on the port, which the sensor could not request from a QM task.
    let owners = manifest().replacen(
        "name = \"gpiod\"\nowner = \"supervisor\"",
        "name = \"gpiod\"\nowner = \"client\"",
        1,
    );
    let manifest = parse(&board_without_chip_select(), &owners).expect("valid");
    let text = generate(&manifest).expect("outputs").task_peripherals;
    assert!(
        text.contains(
            "const _: () = if !chip::ISOLATES_EACH_PIN\n    && (chip::port_pins(SOPHRON_TASK_PERIPHERALS, &[true, false, true], \"gpiod\") != 0 || false)"
        ),
        "{text}"
    );
    assert!(
        text.contains("port `gpiod` of task `client` holds a pin of a task of a higher band"),
        "{text}"
    );
}

/// @relation(SPH-BLD-027, scope=function, role=Verifies)
#[test]
fn a_safety_port_with_a_pin_of_a_qm_task_builds_on_a_port_isolated_chip() {
    // The supervisor (safety) owns the port; the client (QM) owns the I2C bus.
    let owners = manifest().replacen(
        "name = \"i2c2\"\nowner = \"sensor\"",
        "name = \"i2c2\"\nowner = \"client\"",
        1,
    );
    let manifest = parse(&board(), &owners).expect("valid");
    let text = generate(&manifest).expect("outputs").task_peripherals;
    assert!(
        text.contains(
            "const _: () = if !chip::ISOLATES_EACH_PIN\n    && (chip::port_pins(SOPHRON_TASK_PERIPHERALS, &[false, false, false], \"gpiod\") != 0 || false)"
        ),
        "no peripheral of a higher band counts: {text}"
    );
}

/// @relation(SPH-BLD-027, scope=function, role=Verifies)
#[test]
fn an_interrupt_line_of_a_higher_band_on_a_port_is_counted() {
    // The client (QM) owns the port; the sensor (safety) owns the line on it.
    let board = format!("{}{LINES}", board_without_chip_select()).replacen(
        "port = \"gpioe\"\npin = 4",
        "port = \"gpiod\"\npin = 4",
        1,
    );
    let owners = manifest().replacen(
        "name = \"gpiod\"\nowner = \"supervisor\"",
        "name = \"gpiod\"\nowner = \"client\"",
        1,
    );
    let manifest_text = format!(
        "{owners}[[irq]]\nirq = 10\nowner = \"sensor\"\nbit = 2\n\n[[interrupt_line]]\nname = \"ready\"\nowner = \"sensor\"\nbit = 2\n"
    );
    let manifest = parse(&board, &manifest_text).expect("valid");
    let text = generate(&manifest).expect("outputs").task_peripherals;
    assert!(text.contains("\"gpiod\") != 0 || true)"), "{text}");
    assert!(
        text.contains("\"gpiod\") | 0x10),"),
        "PD4 is the line: {text}"
    );
}

/// @relation(SPH-BLD-027, scope=function, role=Verifies)
#[test]
fn an_interrupt_line_of_a_lower_band_on_a_port_is_not_counted() {
    // The supervisor (safety) owns the port; the client (QM) owns the line on it.
    let board = format!("{}{LINES}", board()).replacen(
        "port = \"gpioe\"\npin = 4",
        "port = \"gpiod\"\npin = 4",
        1,
    );
    let manifest_text = format!(
        "{}[[irq]]\nirq = 10\nowner = \"client\"\nbit = 2\n\n[[interrupt_line]]\nname = \"ready\"\nowner = \"client\"\nbit = 2\n",
        manifest()
    );
    let manifest = parse(&board, &manifest_text).expect("valid");
    let text = generate(&manifest).expect("outputs").task_peripherals;
    assert!(text.contains("\"gpiod\") != 0 || false)"), "{text}");
}

/// @relation(SPH-BLD-028, scope=function, role=Verifies)
#[test]
fn a_polling_period_reaches_the_start_code_of_the_owner() {
    let polled = manifest().replacen(
        "name = \"spi1\"\nowner = \"sensor\"",
        "name = \"spi1\"\nowner = \"sensor\"\npoll_us = 500",
        1,
    );
    let manifest = parse(&board(), &polled).expect("valid");
    let sensor = start_of(&manifest, "sensor");
    assert!(sensor.contains("spi1_poll_us: Some(500),"), "{sensor}");
    assert!(sensor.contains("spi1_irq: None,"), "{sensor}");
    let outputs = generate(&manifest).expect("outputs");
    assert!(
        outputs
            .declarations
            .contains("pub spi1_poll_us: Option<u32>,"),
        "{}",
        outputs.declarations
    );
}

/// @relation(SPH-BLD-028, scope=function, role=Verifies)
#[test]
fn a_peripheral_with_no_polling_period_waits_on_its_interrupt() {
    let manifest = parse(&board(), &manifest()).expect("valid");
    let sensor = start_of(&manifest, "sensor");
    assert!(sensor.contains("spi1_poll_us: None,"), "{sensor}");
    assert!(sensor.contains("spi1_irq: None,"), "not granted: {sensor}");
}

/// @relation(SPH-BLD-028, scope=function, role=Verifies)
#[test]
fn a_polling_period_and_the_interrupt_together_stop_the_build() {
    let both = manifest().replacen(
        "name = \"spi1\"\nowner = \"sensor\"",
        "name = \"spi1\"\nowner = \"sensor\"\npoll_us = 500",
        1,
    ) + "\n[[irq]]\nirq = 35\nowner = \"sensor\"\nbit = 2\n";
    let errors = parse(&board(), &both).expect_err("both");
    assert!(
        errors
            .iter()
            .any(|error| error
                .contains("peripheral `spi1` has both a polling period and interrupt 35")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-028, scope=function, role=Verifies)
#[test]
fn a_polling_period_of_zero_stops_the_build() {
    let zero = manifest().replacen(
        "name = \"spi1\"\nowner = \"sensor\"",
        "name = \"spi1\"\nowner = \"sensor\"\npoll_us = 0",
        1,
    );
    let errors = parse(&board(), &zero).expect_err("zero");
    assert!(
        errors
            .iter()
            .any(|error| error.contains("peripheral `spi1` has a polling period of zero")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-028, scope=function, role=Verifies)
#[test]
fn a_granted_interrupt_reaches_the_start_code_with_its_bit() {
    let granted = manifest() + "\n[[irq]]\nirq = 35\nowner = \"sensor\"\nbit = 2\n";
    let manifest = parse(&board(), &granted).expect("valid");
    let sensor = start_of(&manifest, "sensor");
    assert!(sensor.contains("spi1_irq: Some((35, 1 << 2)),"), "{sensor}");
    assert!(sensor.contains("spi1_poll_us: None,"), "{sensor}");
}

/// Two output pins on the chip-select port: a supply enable that no task drives, and an LED that the
/// sensor drives.
const OUTPUTS: &str = r#"
[[output_pin]]
name = "imu_power"
port = "gpiod"
pin = 11
level = "high"
output = "push-pull"

[[output_pin]]
name = "led"
port = "gpiod"
pin = 5
level = "high"
output = "open-drain"
"#;

const OUTPUT_CLIENTS: &str = "\n[[output_pin]]\nname = \"led\"\nclient = \"sensor\"\n";

fn output_board() -> String {
    format!("{}{OUTPUTS}", board())
}

fn output_manifest() -> String {
    format!("{}{OUTPUT_CLIENTS}", manifest())
}

/// @relation(SPH-PORT-104, scope=function, role=Verifies)
#[test]
fn an_output_pin_entry_holds_its_port_pin_level_and_output_type() {
    for (from, to, key) in [
        (
            "level = \"high\"\noutput = \"push-pull\"",
            "output = \"push-pull\"",
            "level",
        ),
        ("output = \"push-pull\"\n", "", "output"),
    ] {
        let missing = output_board().replacen(from, to, 1);
        let error = parse_board(&missing, "test-v7m").expect_err("a key is missing");
        assert!(error.contains(key), "{error}");
    }
    let error = parse(
        &output_board().replacen("level = \"high\"", "level = \"on\"", 1),
        &manifest(),
    )
    .expect_err("the level is low or high");
    assert!(
        error
            .iter()
            .any(|e| e.contains("output pin `imu_power`: the level")),
        "{error:?}"
    );
    let error = parse(
        &output_board().replacen("output = \"open-drain\"", "output = \"weak\"", 1),
        &manifest(),
    )
    .expect_err("the output type is push-pull or open-drain");
    assert!(
        error
            .iter()
            .any(|e| e.contains("output pin `led`: the output type")),
        "{error:?}"
    );
}

/// @relation(SPH-BLD-058, SPH-PORT-040, scope=function, role=Verifies)
#[test]
fn the_owner_of_the_port_gets_each_output_pin_with_its_client() {
    let manifest = parse(&output_board(), &output_manifest()).expect("valid");
    let supervisor = start_of(&manifest, "supervisor");
    for grant in [
        "hs_sophron_task::PinGrant { port: 0, pin: 11, client: None, initial_high: true, output: hs_sophron_task::OutputType::PushPull },",
        "hs_sophron_task::PinGrant { port: 0, pin: 5, client: Some(hs_sophron_task::TaskIndex(1)), initial_high: true, output: hs_sophron_task::OutputType::OpenDrain },",
    ] {
        assert!(supervisor.contains(grant), "{grant}\n{supervisor}");
    }
    assert!(supervisor.contains("grants: [\n"), "{supervisor}");
    assert!(!start_of(&manifest, "sensor").contains("PinGrant"));
}

/// @relation(SPH-BLD-058, scope=function, role=Verifies)
#[test]
fn an_output_pin_on_a_port_with_no_owner_stops_the_build() {
    let board = output_board().replace("port = \"gpiod\"\npin = 11", "port = \"gpioe\"\npin = 11");
    let board =
        format!("{board}\n[[peripheral]]\nname = \"gpioe\"\nbase = 0x58021000\nsize = 0x400\n");
    let errors = parse(&board, &output_manifest()).expect_err("no task drives PE11");
    assert!(
        errors
            .iter()
            .any(|e| e
                .contains("output pin `imu_power`: the manifest gives port `gpioe` to no task")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-058, scope=function, role=Verifies)
#[test]
fn a_manifest_entry_for_an_unknown_or_repeated_output_pin_stops_the_build() {
    let unknown = format!(
        "{}\n[[output_pin]]\nname = \"buzzer\"\nclient = \"sensor\"\n",
        manifest()
    );
    let errors = parse(&output_board(), &unknown).expect_err("no such pin");
    assert!(
        errors
            .iter()
            .any(|e| e.contains("output pin `buzzer` is not a pin of board `test-board`")),
        "{errors:?}"
    );
    let twice = format!("{}{OUTPUT_CLIENTS}", output_manifest());
    let errors = parse(&output_board(), &twice).expect_err("one pin, two entries");
    assert!(
        errors
            .iter()
            .any(|e| e.contains("the manifest names output pin `led` two times")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-058, SPH-BLD-016, scope=function, role=Verifies)
#[test]
fn an_output_pin_with_a_second_function_stops_the_build() {
    let on_select = output_board().replacen("pin = 11\nlevel", "pin = 9\nlevel", 1);
    let errors = parse(&on_select, &output_manifest()).expect_err("PD9 is the chip select");
    assert!(
        errors.iter().any(|e| e
            .contains("pin 9 of `gpiod` is output pin `imu_power` and the chip select of `imu`")),
        "{errors:?}"
    );
    let unowned_line = format!(
        "{}\n[[interrupt_line]]\nname = \"ready\"\ncontroller = \"exti\"\nport = \"gpiod\"\npin = 5\nedge = \"rising\"\nirq = 10\n",
        output_board()
    );
    let errors = parse(&unowned_line, &output_manifest()).expect_err("PD5 is a line of the board");
    assert!(
        errors
            .iter()
            .any(|e| e.contains("pin 5 of `gpiod` is output pin `led` and interrupt line `ready`")),
        "{errors:?}"
    );
    let controlled = format!(
        "{}\n[[controlled_pin]]\nname = \"servo\"\nport = \"gpiod\"\npin = 5\nlevel = \"low\"\npull = \"down\"\n",
        output_board()
    );
    let errors = parse(&controlled, &output_manifest()).expect_err("PD5 is a controlled pin");
    assert!(
        errors
            .iter()
            .any(|e| e.contains("pin 5 of `gpiod` is output pin `led` and controlled pin `servo`")),
        "{errors:?}"
    );
    let manifest = parse(&output_board(), &output_manifest()).expect("valid");
    let text = generate(&manifest).expect("outputs").task_peripherals;
    assert!(
        text.contains(
            "pin 11 of `gpiod`, output pin `imu_power`, is a pin of a peripheral of a task"
        ),
        "{text}"
    );
}

/// @relation(SPH-BLD-058, SPH-PORT-040, scope=function, role=Verifies)
#[test]
fn two_output_pins_on_one_pin_or_with_one_name_stop_the_build() {
    let one_pin = output_board().replacen("pin = 5\nlevel", "pin = 11\nlevel", 1);
    let errors = parse(&one_pin, &output_manifest()).expect_err("PD11 is two output pins");
    assert!(
        errors
            .iter()
            .any(|e| e.contains("pin 11 of `gpiod` is output pin `imu_power` and output pin `led`")),
        "{errors:?}"
    );
    let one_name = output_board().replacen("name = \"imu_power\"", "name = \"led\"", 1);
    let errors = parse(&one_name, &output_manifest()).expect_err("two pins named led");
    assert!(
        errors
            .iter()
            .any(|e| e.contains("the board declares output pin `led` two times")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-058, scope=function, role=Verifies)
#[test]
fn an_output_pin_name_that_is_not_a_free_field_name_stops_the_build() {
    for (name, message) in [
        (
            "imu-power",
            "the output pin name `imu-power` is not a Rust identifier",
        ),
        (
            "grants",
            "the output pin name `grants` is the name of another field",
        ),
        (
            "imu",
            "the output pin name `imu` is the name of another field",
        ),
        (
            "spi1",
            "the output pin name `spi1` is the name of another field",
        ),
        (
            "spi1_irq",
            "the output pin name `spi1_irq` is the name of another field",
        ),
        (
            "gpiod_poll_us",
            "the output pin name `gpiod_poll_us` is the name of another field",
        ),
    ] {
        let board = output_board().replacen("name = \"led\"", &format!("name = \"{name}\""), 1);
        let manifest =
            output_manifest().replacen("name = \"led\"", &format!("name = \"{name}\""), 1);
        let errors = parse(&board, &manifest).expect_err(name);
        assert!(
            errors.iter().any(|e| e.contains(message)),
            "{name}: {errors:?}"
        );
    }
}

/// @relation(SPH-BLD-058, SPH-BLD-016, scope=function, role=Verifies)
#[test]
fn an_output_pin_for_a_client_that_may_not_send_to_the_driver_stops_the_build() {
    let to_client = output_manifest().replacen("client = \"sensor\"", "client = \"client\"", 1);
    let errors =
        parse(&output_board(), &to_client).expect_err("the client may not send to the supervisor");
    assert!(
        errors.iter().any(|e| e.contains(
            "output pin `led` is granted to `client`, which may not send to `supervisor`"
        )),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-026, SPH-BLD-058, scope=function, role=Verifies)
#[test]
fn the_owner_of_a_port_does_not_hold_its_output_pins() {
    let manifest = parse(&output_board(), &output_manifest()).expect("valid");
    let text = generate(&manifest).expect("outputs").task_peripherals;
    // PD5, PD9 and PD11: the LED, the chip select and the supply enable.
    assert!(
        text.contains(
            "!(chip::port_pins(SOPHRON_TASK_PERIPHERALS, &[true; 3], \"gpiod\") | 0xa20),"
        ),
        "{text}"
    );
}

/// Each output type of the task interface has a name in the board declaration. The `match` has no
/// wildcard, so a new type fails to compile here until the build tool generates it.
/// @relation(SPH-PORT-104, SPH-BLD-058, scope=function, role=Verifies)
#[test]
fn each_output_type_has_a_name_in_the_board_declaration() {
    for output in [
        hs_sophron_task::OutputType::PushPull,
        hs_sophron_task::OutputType::OpenDrain,
    ] {
        let (name, generated) = match output {
            hs_sophron_task::OutputType::PushPull => ("push-pull", "PushPull"),
            hs_sophron_task::OutputType::OpenDrain => ("open-drain", "OpenDrain"),
        };
        let board =
            output_board().replacen("output = \"push-pull\"", &format!("output = \"{name}\""), 1);
        let manifest = parse(&board, &output_manifest()).expect("valid");
        let supervisor = start_of(&manifest, "supervisor");
        assert!(
            supervisor.contains(&format!("pin: 11, client: None, initial_high: true, output: hs_sophron_task::OutputType::{generated} }}")),
            "{name}: {supervisor}"
        );
    }
}

/// @relation(SPH-BLD-058, scope=function, role=Verifies)
#[test]
fn the_client_of_an_output_pin_gets_a_handle_of_the_pin() {
    let manifest = parse(&output_board(), &output_manifest()).expect("valid");
    let sensor = start_of(&manifest, "sensor");
    assert!(
        sensor.contains(
            "led: hs_sophron_task::OutputPinHandle::from_start_code(hs_sophron_task::TaskIndex(0), 0, 5),"
        ),
        "{sensor}"
    );
    assert!(
        !start_of(&manifest, "supervisor").contains("OutputPinHandle"),
        "the driver gets the grant, not the handle"
    );
}
