// @relation(SPH-PORT-028, SPH-BLD-015, SPH-BLD-016, SPH-BLD-021, SPH-BLD-058, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The devices on the buses of the tasks, from the board declarations (SPH-PORT-028), with the
//! checks that stop the build on a conflict (SPH-BLD-016).
//!
//! A device is in a system when the manifest gives its bus to a task. Each board of the manifest
//! shall declare the same devices, so that the task executables do not depend on the board
//! (SPH-PORT-023). The chip select of an SPI device is a pin of a GPIO port that another task
//! owns; that task drives the pin for the owner of the bus (SPH-PORT-040). A line of a shared
//! interrupt controller is an interrupt of its owner, which the chip layer sets at reset
//! (SPH-BLD-021).

use crate::board::{Catalogue, I2cDevice, SpiDevice};
use crate::manifest::{Peripheral, Task};

/// An SPI device of the system, with its owner and the driver of its chip select.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemSpiDevice {
    /// The declaration.
    pub device: SpiDevice,
    /// The task that owns the bus.
    pub owner: String,
    /// The task that owns the GPIO port of the chip select.
    pub select_driver: String,
    /// The number of the port among the ports that the driver owns, in manifest order.
    pub select_port_index: u8,
}

/// An I2C device of the system, with its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemI2cDevice {
    /// The declaration.
    pub device: I2cDevice,
    /// The task that owns the bus.
    pub owner: String,
}

/// The devices of a system.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Devices {
    /// The SPI devices, in the order of the board declaration.
    pub spi: Vec<SystemSpiDevice>,
    /// The I2C devices, in the order of the board declaration.
    pub i2c: Vec<SystemI2cDevice>,
}

impl Devices {
    /// The SPI devices on the buses of a task.
    pub fn spi_of(&self, task: &Task) -> Vec<&SystemSpiDevice> {
        let mut found = Vec::new();
        for device in &self.spi {
            if device.owner == task.name {
                found.push(device);
            }
        }
        found
    }

    /// The I2C devices on the buses of a task.
    pub fn i2c_of(&self, task: &Task) -> Vec<&SystemI2cDevice> {
        let mut found = Vec::new();
        for device in &self.i2c {
            if device.owner == task.name {
                found.push(device);
            }
        }
        found
    }

    /// The chip selects that a GPIO driver task drives, for the pin grants of its start code.
    pub fn selects_of(&self, task: &Task) -> Vec<&SystemSpiDevice> {
        let mut found = Vec::new();
        for device in &self.spi {
            if device.select_driver == task.name {
                found.push(device);
            }
        }
        found
    }
}

fn owner_of<'manifest>(peripherals: &'manifest [Peripheral], name: &str) -> Option<&'manifest str> {
    for peripheral in peripherals {
        if peripheral.name == name {
            return Some(&peripheral.owner);
        }
    }
    None
}

/// The number of a GPIO port among the ports that its owner owns, in manifest order.
fn port_index(peripherals: &[Peripheral], owner: &str, port: &str) -> u8 {
    let mut index: u8 = 0;
    for peripheral in peripherals {
        if peripheral.name == port {
            return index;
        }
        if peripheral.owner == owner {
            index = index.saturating_add(1);
        }
    }
    index
}

/// Gives the devices of the system, or one message for each defect (SPH-BLD-015, SPH-BLD-016).
pub fn resolve(catalogue: &Catalogue, peripherals: &[Peripheral]) -> (Devices, Vec<String>) {
    let mut devices = Devices::default();
    let mut errors = Vec::new();
    let Some((first_name, first)) = catalogue.boards.first() else {
        return (devices, errors);
    };
    for (name, board) in &catalogue.boards {
        let same = board.spi_devices == first.spi_devices && board.i2c_devices == first.i2c_devices;
        if !same {
            errors.push(format!(
                "board `{name}` declares other devices than board `{first_name}`"
            ));
        }
    }
    for device in &first.spi_devices {
        resolve_spi(device, first, peripherals, &mut devices, &mut errors);
    }
    for device in &first.i2c_devices {
        resolve_i2c(device, first, peripherals, &mut devices, &mut errors);
    }
    check_conflicts(&first.spi_devices, &first.i2c_devices, &mut errors);
    (devices, errors)
}

fn resolve_spi(
    device: &SpiDevice,
    board: &crate::board::Board,
    peripherals: &[Peripheral],
    devices: &mut Devices,
    errors: &mut Vec<String>,
) {
    let declared = board.peripheral(&device.bus).is_some();
    let port_declared = board.peripheral(&device.select_port).is_some();
    if !(declared && port_declared) {
        errors.push(format!(
            "device `{}`: the board does not declare bus `{}` or chip-select port `{}`",
            device.name, device.bus, device.select_port
        ));
        return;
    }
    let Some(owner) = owner_of(peripherals, &device.bus) else {
        return;
    };
    let Some(driver) = owner_of(peripherals, &device.select_port) else {
        errors.push(format!(
            "device `{}`: the manifest gives chip-select port `{}` to no task",
            device.name, device.select_port
        ));
        return;
    };
    if device.mode >= 4 {
        errors.push(format!(
            "device `{}`: the clock mode is out of range",
            device.name
        ));
    }
    devices.spi.push(SystemSpiDevice {
        device: device.clone(),
        owner: owner.to_owned(),
        select_driver: driver.to_owned(),
        select_port_index: port_index(peripherals, driver, &device.select_port),
    });
}

fn resolve_i2c(
    device: &I2cDevice,
    board: &crate::board::Board,
    peripherals: &[Peripheral],
    devices: &mut Devices,
    errors: &mut Vec<String>,
) {
    if board.peripheral(&device.bus).is_none() {
        errors.push(format!(
            "device `{}`: the board does not declare bus `{}`",
            device.name, device.bus
        ));
        return;
    }
    if device.address > 0x7F {
        errors.push(format!(
            "device `{}`: address 0x{:x} is not a 7-bit address",
            device.name, device.address
        ));
    }
    let Some(owner) = owner_of(peripherals, &device.bus) else {
        return;
    };
    devices.i2c.push(SystemI2cDevice {
        device: device.clone(),
        owner: owner.to_owned(),
    });
}

/// Two devices with one chip select, and two devices with one address on one I2C bus, stop the
/// build (SPH-BLD-016). The check covers each device of the board declaration, also a device whose
/// bus no task owns, because the clash is a defect of the declaration. Each chip select is granted to
/// the one owner of its bus, so a pin with one chip select is granted to one task.
fn check_conflicts(spi: &[SpiDevice], i2c: &[I2cDevice], errors: &mut Vec<String>) {
    for (index, first) in spi.iter().enumerate() {
        for second in spi.iter().skip(index.saturating_add(1)) {
            let same_port = first.select_port == second.select_port;
            let same_pin = first.select_pin == second.select_pin;
            if same_port && same_pin {
                errors.push(format!(
                    "pin {} of `{}` is the chip select of `{}` and of `{}`",
                    first.select_pin, first.select_port, first.name, second.name
                ));
            }
        }
    }
    for (index, first) in i2c.iter().enumerate() {
        for second in i2c.iter().skip(index.saturating_add(1)) {
            let same_bus = first.bus == second.bus;
            let same_address = first.address == second.address;
            if same_bus && same_address {
                errors.push(format!(
                    "address 0x{:x} on `{}` is the address of `{}` and of `{}`",
                    first.address, first.bus, first.name, second.name
                ));
            }
        }
    }
}

/// A line of a shared interrupt controller that the manifest gives to a task (SPH-BLD-021).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemLine {
    /// The declaration of the board.
    pub line: crate::board::InterruptLine,
    /// The owner task.
    pub owner: String,
    /// The notification bit index.
    pub bit: u8,
}

/// A line as the manifest gives it.
#[derive(Clone, Debug, serde::Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RawLine {
    /// The name of the line in the board declaration.
    pub name: String,
    /// The owner task.
    pub owner: String,
    /// The notification bit index.
    pub bit: u8,
}

/// The edges that a line can take.
const EDGES: [&str; 3] = ["rising", "falling", "both"];

/// Gives the lines of the system, or one message for each defect (SPH-BLD-021). Each board of the
/// manifest shall declare the same lines.
pub fn resolve_lines(catalogue: &Catalogue, raw: &[RawLine]) -> (Vec<SystemLine>, Vec<String>) {
    let mut lines = Vec::new();
    let mut errors = Vec::new();
    let Some((first_name, first)) = catalogue.boards.first() else {
        return (lines, errors);
    };
    for (name, board) in &catalogue.boards {
        if board.interrupt_lines != first.interrupt_lines {
            errors.push(format!(
                "board `{name}` declares other interrupt lines than board `{first_name}`"
            ));
        }
    }
    for entry in raw {
        let Some(line) = first.interrupt_line(&entry.name) else {
            errors.push(format!(
                "interrupt line `{}` is not a line of board `{first_name}`",
                entry.name
            ));
            continue;
        };
        if !EDGES.contains(&line.edge.as_str()) {
            errors.push(format!(
                "interrupt line `{}`: the edge is not valid",
                line.name
            ));
        }
        lines.push(SystemLine {
            line: line.clone(),
            owner: entry.owner.clone(),
            bit: entry.bit,
        });
    }
    check_shared_interrupts(&lines, &mut errors);
    (lines, errors)
}

/// Two lines of one interrupt that belong to different tasks stop the build: the kernel posts the
/// bits of an interrupt to one owner (SPH-BLD-021).
fn check_shared_interrupts(lines: &[SystemLine], errors: &mut Vec<String>) {
    for (index, first) in lines.iter().enumerate() {
        for second in lines.iter().skip(index.saturating_add(1)) {
            let same_irq = first.line.irq == second.line.irq;
            if same_irq && first.owner != second.owner {
                errors.push(format!(
                    "lines `{}` and `{}` share interrupt {} but belong to `{}` and `{}`",
                    first.line.name, second.line.name, first.line.irq, first.owner, second.owner
                ));
            }
            if same_irq && first.bit != second.bit {
                errors.push(format!(
                    "lines `{}` and `{}` share interrupt {} but have other notification bits",
                    first.line.name, second.line.name, first.line.irq
                ));
            }
        }
    }
}

/// A line whose pin is a chip select of a device stops the build: a pin has one function
/// (SPH-BLD-021, SPH-BLD-016).
pub fn check_line_pins(lines: &[SystemLine], devices: &Devices, errors: &mut Vec<String>) {
    for line in lines {
        for device in &devices.spi {
            let same_port = device.device.select_port == line.line.port;
            if same_port && device.device.select_pin == line.line.pin {
                errors.push(format!(
                    "pin {} of `{}` is interrupt line `{}` and the chip select of `{}`",
                    line.line.pin, line.line.port, line.line.name, device.device.name
                ));
            }
        }
    }
}

/// A pin grant whose client may not send to the task that owns the port stops the build
/// (SPH-BLD-016). A task sends only to a task of higher priority, and each safety task is above each
/// QM task, so a GPIO driver task with a safety client is then a safety task.
pub fn check_grant_directions(devices: &Devices, tasks: &[Task], errors: &mut Vec<String>) {
    for device in &devices.spi {
        let mut may_send = false;
        for task in tasks {
            let client = task.name == device.owner;
            let sends = task.sends_to.contains(&device.select_driver);
            may_send = may_send || (client && sends);
        }
        if !may_send {
            errors.push(format!(
                "the chip select of `{}` is granted to `{}`, which may not send to `{}`",
                device.device.name, device.owner, device.select_driver
            ));
        }
    }
}

/// An output pin of the board in the system, with the task that drives its port and its client
/// (SPH-BLD-058).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemOutputPin {
    /// The declaration of the board.
    pub pin: crate::board::OutputPin,
    /// The task that owns the GPIO port of the pin.
    pub driver: String,
    /// The number of the port among the ports that the driver owns, in manifest order.
    pub port_index: u8,
    /// The client task, or none: the pin then keeps its initial level.
    pub client: Option<String>,
}

/// An output pin as the manifest gives it to a client.
#[derive(Clone, Debug, serde::Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RawOutputPin {
    /// The name of the pin in the board declaration.
    pub name: String,
    /// The client task.
    pub client: String,
}

/// The levels and output types that an output pin can take.
const LEVELS: [&str; 2] = ["low", "high"];
const OUTPUT_TYPES: [&str; 2] = ["push-pull", "open-drain"];

/// Gives the output pins of the system, or one message for each defect (SPH-BLD-058). Each board of
/// the manifest shall declare the same output pins.
pub fn resolve_outputs(
    catalogue: &Catalogue,
    peripherals: &[Peripheral],
    raw: &[RawOutputPin],
) -> (Vec<SystemOutputPin>, Vec<String>) {
    let mut outputs = Vec::new();
    let mut errors = Vec::new();
    let Some((first_name, first)) = catalogue.boards.first() else {
        return (outputs, errors);
    };
    for (name, board) in &catalogue.boards {
        if board.output_pins != first.output_pins {
            errors.push(format!(
                "board `{name}` declares other output pins than board `{first_name}`"
            ));
        }
    }
    check_output_entries(first_name, &first.output_pins, raw, &mut errors);
    check_output_duplicates(&first.output_pins, &mut errors);
    for pin in &first.output_pins {
        if !LEVELS.contains(&pin.level.as_str()) {
            errors.push(format!(
                "output pin `{}`: the level is not low or high",
                pin.name
            ));
        }
        if !OUTPUT_TYPES.contains(&pin.output.as_str()) {
            errors.push(format!(
                "output pin `{}`: the output type is not push-pull or open-drain",
                pin.name
            ));
        }
        let Some(driver) = owner_of(peripherals, &pin.port) else {
            errors.push(format!(
                "output pin `{}`: the manifest gives port `{}` to no task",
                pin.name, pin.port
            ));
            continue;
        };
        let mut client = None;
        for entry in raw {
            if entry.name == pin.name {
                client = Some(entry.client.clone());
            }
        }
        outputs.push(SystemOutputPin {
            pin: pin.clone(),
            driver: driver.to_owned(),
            port_index: port_index(peripherals, driver, &pin.port),
            client,
        });
    }
    (outputs, errors)
}

/// A manifest entry for a pin that the board does not declare, and a pin that the manifest names two
/// times, stop the build (SPH-BLD-058).
fn check_output_entries(
    board: &str,
    pins: &[crate::board::OutputPin],
    raw: &[RawOutputPin],
    errors: &mut Vec<String>,
) {
    for (index, entry) in raw.iter().enumerate() {
        let mut declared = false;
        for pin in pins {
            declared = declared || pin.name == entry.name;
        }
        if !declared {
            errors.push(format!(
                "output pin `{}` is not a pin of board `{board}`",
                entry.name
            ));
        }
        for later in raw.iter().skip(index.saturating_add(1)) {
            if later.name == entry.name {
                errors.push(format!(
                    "the manifest names output pin `{}` two times",
                    entry.name
                ));
            }
        }
    }
}

/// Two output pins of the board with one name, and two output pins on one pin of one port, stop the
/// build: a pin has one function, and the second grant would decide the level of the first
/// (SPH-BLD-058, SPH-PORT-040).
fn check_output_duplicates(pins: &[crate::board::OutputPin], errors: &mut Vec<String>) {
    for (index, first) in pins.iter().enumerate() {
        for second in pins.iter().skip(index.saturating_add(1)) {
            if first.name == second.name {
                errors.push(format!(
                    "the board declares output pin `{}` two times",
                    first.name
                ));
            }
            if first.port == second.port && first.pin == second.pin {
                errors.push(format!(
                    "pin {} of `{}` is output pin `{}` and output pin `{}`",
                    first.pin, first.port, first.name, second.name
                ));
            }
        }
    }
}

/// An output pin that is also a chip select, the pin of an interrupt line or a controlled pin of the
/// board stops the build: a pin has one function (SPH-BLD-058). The check covers each line of the
/// board, also a line that no task owns, as for the chip selects. The kernel build checks the pins of
/// the peripherals, which the chip layer holds.
pub fn check_output_pins(
    outputs: &[SystemOutputPin],
    catalogue: &Catalogue,
    errors: &mut Vec<String>,
) {
    let Some((_, board)) = catalogue.boards.first() else {
        return;
    };
    for output in outputs {
        let pin = &output.pin;
        for device in &board.spi_devices {
            if device.select_port == pin.port && device.select_pin == pin.pin {
                errors.push(format!(
                    "pin {} of `{}` is output pin `{}` and the chip select of `{}`",
                    pin.pin, pin.port, pin.name, device.name
                ));
            }
        }
        for line in &board.interrupt_lines {
            if line.port == pin.port && line.pin == pin.pin {
                errors.push(format!(
                    "pin {} of `{}` is output pin `{}` and interrupt line `{}`",
                    pin.pin, pin.port, pin.name, line.name
                ));
            }
        }
        for controlled in &board.controlled_pins {
            if controlled.port == pin.port && controlled.pin == pin.pin {
                errors.push(format!(
                    "pin {} of `{}` is output pin `{}` and controlled pin `{}`",
                    pin.pin, pin.port, pin.name, controlled.name
                ));
            }
        }
    }
}

/// An output pin whose client may not send to the task that owns the port stops the build
/// (SPH-BLD-058, SPH-BLD-016).
pub fn check_output_directions(
    outputs: &[SystemOutputPin],
    tasks: &[Task],
    errors: &mut Vec<String>,
) {
    for output in outputs {
        let Some(client) = &output.client else {
            continue;
        };
        let mut may_send = false;
        for task in tasks {
            may_send = may_send || (&task.name == client && task.sends_to.contains(&output.driver));
        }
        if !may_send {
            errors.push(format!(
                "output pin `{}` is granted to `{client}`, which may not send to `{}`",
                output.pin.name, output.driver
            ));
        }
    }
}
