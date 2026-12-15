// @relation(SPH-PORT-020, SPH-PORT-021, SPH-PORT-022, SPH-PORT-028, SPH-PORT-029, SPH-PORT-043, SPH-BLD-022, SPH-BLD-025, SPH-PORT-054, SPH-BLD-031, SPH-MC-043, SPH-PORT-066, SPH-PORT-067, SPH-PORT-075, SPH-PORT-070, SPH-PORT-071, SPH-BLD-037, SPH-BLD-038, SPH-PROC-040, SPH-PORT-084, SPH-BLD-045, SPH-BLD-046, SPH-BLD-056, SPH-PORT-104, SPH-BLD-059, SPH-BLD-063, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The board family and board declarations (SPH-PORT-020, SPH-PORT-021).
//!
//! The declaration of family `F` is the file `boards/F/F.toml`; the declaration of board `B` of
//! family `F` is the file `boards/F/B.toml` (SPH-PORT-022). Each file is flat: it states each value
//! itself, and the parser refuses an unknown key.

use serde::Deserialize;
use std::path::Path;

/// A memory area: a base and a size in bytes.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Area {
    /// The base address.
    pub base: u32,
    /// The size in bytes.
    pub size: u32,
}

/// A board family: the unit of binary compatibility of task executables (SPH-PORT-020).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Family {
    /// The instruction set of the task executables, or `host` for the host port.
    pub instruction_set: String,
    /// The floating-point ABI of the task executables: `soft`, `hard`, or `native` for the host
    /// port.
    pub float_abi: String,
    /// The rules of the memory protection unit: `pmsav7`, `pmsav8`, or `none` for a family without
    /// one.
    pub region_rules: String,
    /// The number of regions that one task may use, or 0 for a family without a memory protection
    /// unit.
    pub task_regions: u8,
    /// The memory area of the task code.
    pub task_code: Area,
    /// The memory area of the task data.
    pub task_data: Area,
    /// The bus masters other than the processor that reach the task data area (SPH-PORT-043).
    #[serde(default)]
    pub dma_masters: Vec<String>,
    /// The groups of bus masters that share one bus-level access domain (SPH-BLD-056). A bus master
    /// that is in no group is alone in its domain, so a group has two or more members of
    /// `dma_masters`. The entries are tables.
    #[serde(default, rename = "dma_domain")]
    pub dma_domains: Vec<DmaDomain>,
    /// The task data area of each core other than core 0, for a family of more than one core
    /// (SPH-MC-043).
    #[serde(default, rename = "core")]
    pub cores: Vec<FamilyCore>,
    /// The memory that tasks of more than one core use, for a family of more than one core
    /// (SPH-MC-043).
    #[serde(default)]
    pub shared_data: Option<Area>,
}

/// A group of bus masters that share one bus-level access domain (SPH-BLD-056). The build tool gives
/// the peripherals and the DMA buffers of the group to one task.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DmaDomain {
    /// The bus masters of the group, as `dma_masters` names them.
    pub masters: Vec<String>,
}

/// The task data area of a core other than core 0 (SPH-MC-043). The keys are flat.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FamilyCore {
    /// The index of the core, 1 or more.
    pub index: u8,
    /// The base of the task data area of the core.
    pub task_data_base: u32,
    /// The size of the task data area of the core in bytes.
    pub task_data_size: u32,
    /// The instruction set of the tasks of the core, when it is not the instruction set of the
    /// family (SPH-PORT-067).
    #[serde(default)]
    pub instruction_set: Option<String>,
    /// The floating-point ABI of the tasks of the core, when it is not the ABI of the family.
    #[serde(default)]
    pub float_abi: Option<String>,
    /// The region rules of the core, when they are not the rules of the family.
    #[serde(default)]
    pub region_rules: Option<String>,
    /// The number of regions that one task of the core may use, when it is not the number of the
    /// family.
    #[serde(default)]
    pub task_regions: Option<u8>,
}

/// The architecture facts of one core: the instruction set and the floating-point ABI of its task
/// executables, its region rules and the number of regions of one of its tasks (SPH-PORT-067).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoreArch {
    /// The instruction set.
    pub instruction_set: String,
    /// The floating-point ABI.
    pub float_abi: String,
    /// The region rules: `pmsav7`, `pmsav8`, `napot` or `none`.
    pub region_rules: String,
    /// The number of regions of one task.
    pub task_regions: u8,
}

impl FamilyCore {
    /// Gives the task data area of the core.
    pub fn task_data(&self) -> Area {
        Area {
            base: self.task_data_base,
            size: self.task_data_size,
        }
    }
}

impl Family {
    /// Gives the architecture facts of core `core`: those that the core states, and those of the
    /// family for each fact that it does not state, or `None` for a core that the family does not
    /// have (SPH-PORT-067).
    pub fn arch_of(&self, core: u8) -> Option<CoreArch> {
        let mut arch = CoreArch {
            instruction_set: self.instruction_set.clone(),
            float_abi: self.float_abi.clone(),
            region_rules: self.region_rules.clone(),
            task_regions: self.task_regions,
        };
        if core == 0 {
            return Some(arch);
        }
        let mut found = None;
        for entry in &self.cores {
            if entry.index == core {
                found = Some(entry);
            }
        }
        let Some(entry) = found else {
            return None;
        };
        if let Some(value) = &entry.instruction_set {
            arch.instruction_set = value.clone();
        }
        if let Some(value) = &entry.float_abi {
            arch.float_abi = value.clone();
        }
        if let Some(value) = &entry.region_rules {
            arch.region_rules = value.clone();
        }
        if let Some(value) = entry.task_regions {
            arch.task_regions = value;
        }
        Some(arch)
    }

    /// Gives the task data area of core `core`, or `None` for a core that the family does not have.
    pub fn task_data_of(&self, core: u8) -> Option<Area> {
        if core == 0 {
            return Some(self.task_data);
        }
        for entry in &self.cores {
            if entry.index == core {
                return Some(entry.task_data());
            }
        }
        None
    }

    /// Gives the number of cores of the family.
    pub fn core_count(&self) -> usize {
        self.cores.len().saturating_add(1)
    }
}

/// A named memory area of a board.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Memory {
    /// The name.
    pub name: String,
    /// The base address.
    pub base: u32,
    /// The size in bytes.
    pub size: u32,
}

/// A peripheral instance of a board.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BoardPeripheral {
    /// The name, which a manifest uses to give the peripheral to a task.
    pub name: String,
    /// The base address.
    pub base: u32,
    /// The size in bytes.
    pub size: u32,
    /// The interrupt number, or `None` for a peripheral with no interrupt of its own.
    #[serde(default)]
    pub irq: Option<u8>,
    /// The kind of bus master that the peripheral holds, when it holds one (SPH-PORT-044,
    /// SPH-PORT-045): `engine` for a DMA engine that a DMA task serves to its clients, `own` for a
    /// peripheral that moves its own data, for example a network or a card controller.
    #[serde(default)]
    pub bus_master: Option<String>,
    /// For a USB peripheral: 1 when the board connects VBUS to the VBUS sensing input of the core,
    /// else 0 (SPH-BLD-022). The chip layer refuses a USB peripheral without it, and another
    /// peripheral with it.
    #[serde(default)]
    pub vbus_detect: Option<u8>,
    /// For a card controller: the GPIO port of the card detect switch, when the board connects one
    /// (SPH-BLD-025).
    #[serde(default)]
    pub card_detect_port: Option<String>,
    /// For a card controller: the pin of the card detect switch. The kernel build checks it against
    /// the pin count of its port (SPH-BLD-033).
    #[serde(default)]
    pub card_detect_pin: Option<u8>,
    /// For the doorbell of a core: the core that a write to it interrupts (SPH-MC-011).
    #[serde(default)]
    pub rings_core: Option<u8>,
    /// For a network peripheral: the speed of the link in Mbit/s, 10 or 100 (SPH-PORT-084).
    #[serde(default)]
    pub link_speed_mbps: Option<u32>,
    /// For a network peripheral: the duplex of the link, `full` or `half` (SPH-PORT-084).
    #[serde(default)]
    pub link_duplex: Option<String>,
    /// 1 when the peripheral lies in a read-only area of the chip layer, so that its owner reads it
    /// and does not write it, else 0 (SPH-BLD-059). The kernel build checks the value against the
    /// chip layer.
    #[serde(default)]
    pub read_only: Option<u8>,
}

/// @relation(SPH-BLD-062, SPH-PORT-111, scope=function)
/// A task memory area of a board: memory of the product that one task owns, with its kinds
/// (SPH-PORT-111). A manifest gives it to a task as it gives a peripheral.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TaskArea {
    /// The name, which a manifest uses to give the area to a task.
    pub name: String,
    /// The base address.
    pub base: u32,
    /// The size in bytes.
    pub size: u32,
    /// 1 when only a safety task may own the area, else 0 (SPH-PORT-111).
    #[serde(default)]
    pub safety: Option<u8>,
    /// 1 when the owner reads the area and does not write it, else 0 (SPH-PORT-111).
    #[serde(default)]
    pub read_only: Option<u8>,
}

impl TaskArea {
    /// Tells whether only a safety task may own the area.
    pub fn is_safety(&self) -> bool {
        self.safety == Some(1)
    }

    /// Tells whether the owner reads the area and does not write it.
    pub fn is_read_only(&self) -> bool {
        self.read_only == Some(1)
    }

    /// Gives the area as a base and a size.
    pub fn area(&self) -> Area {
        Area {
            base: self.base,
            size: self.size,
        }
    }
}

/// The link of a network peripheral, as a board declaration states it (SPH-PORT-084).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    /// The speed in Mbit/s: 10 or 100.
    pub speed_mbps: u32,
    /// True for full duplex.
    pub full_duplex: bool,
}

/// The speeds of a link in Mbit/s (SPH-BLD-045).
const LINK_SPEEDS: [u32; 2] = [10, 100];

impl BoardPeripheral {
    /// Gives the link that the declaration states, or `None` when it states none. The parse of the
    /// board has checked both keys (SPH-BLD-045).
    pub fn link(&self) -> Option<Link> {
        let (Some(speed_mbps), Some(duplex)) = (self.link_speed_mbps, &self.link_duplex) else {
            return None;
        };
        Some(Link {
            speed_mbps,
            full_duplex: duplex == "full",
        })
    }

    /// Gives a message when the declaration states one key of the link without the other, a speed
    /// other than 10 or 100 Mbit/s, or a duplex other than `full` or `half` (SPH-BLD-045).
    fn link_error(&self) -> Option<String> {
        let name = &self.name;
        let (speed, duplex) = (self.link_speed_mbps, &self.link_duplex);
        if let (Some(_), None) = (speed, duplex) {
            return Some(format!(
                "peripheral `{name}` states `link_speed_mbps` without `link_duplex`"
            ));
        }
        if let (None, Some(_)) = (speed, duplex) {
            return Some(format!(
                "peripheral `{name}` states `link_duplex` without `link_speed_mbps`"
            ));
        }
        if let Some(speed) = speed {
            if !LINK_SPEEDS.contains(&speed) {
                return Some(format!(
                    "peripheral `{name}` states `link_speed_mbps = {speed}`; the speeds are 10 and 100"
                ));
            }
        }
        let Some(duplex) = duplex else {
            return None;
        };
        let known = duplex == "full" || duplex == "half";
        if !known {
            return Some(format!(
                "peripheral `{name}` states `link_duplex = \"{duplex}\"`; the values are `full` and `half`"
            ));
        }
        None
    }

    /// Gives the VBUS sensing that the declaration states, or `None` when it states none.
    pub fn vbus_sensing(&self) -> Option<bool> {
        let Some(value) = self.vbus_detect else {
            return None;
        };
        Some(value == 1)
    }

    /// Tells whether the board declares the peripheral read-only (SPH-BLD-059).
    pub fn is_read_only(&self) -> bool {
        self.read_only == Some(1)
    }
}

/// A device on an SPI bus (SPH-PORT-028). The build tool reads the entry; the kernel executable
/// reads none.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SpiDevice {
    /// The name, which the constants of the device take.
    pub name: String,
    /// The SPI bus peripheral.
    pub bus: String,
    /// The GPIO port peripheral of the chip select.
    pub select_port: String,
    /// The pin of the chip select. The kernel build checks it against the pin count of its port
    /// (SPH-BLD-033).
    pub select_pin: u8,
    /// The clock mode, 0 to 3.
    pub mode: u8,
    /// The highest clock in hertz.
    pub max_hz: u32,
}

/// A device on an I2C bus (SPH-PORT-028). The build tool reads the entry; the kernel executable
/// reads none.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct I2cDevice {
    /// The name, which the constants of the device take.
    pub name: String,
    /// The I2C bus peripheral.
    pub bus: String,
    /// The 7-bit address.
    pub address: u8,
}

/// A line of a shared interrupt controller that a task can own (SPH-PORT-029).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct InterruptLine {
    /// The name, which a manifest uses to give the line to a task.
    pub name: String,
    /// The shared controller, as the chip layer names it, for example `exti`.
    pub controller: String,
    /// The GPIO port of the pin, as the chip layer names it, for example `gpioe`. The port need not
    /// be a peripheral that a task can own: the chip layer sets the pin as an input.
    pub port: String,
    /// The pin. The kernel build checks it against the pin count of its port (SPH-BLD-033).
    pub pin: u8,
    /// The edge: `rising`, `falling` or `both`.
    pub edge: String,
    /// The interrupt of the line.
    pub irq: u8,
}

/// One source of an interrupt line that the board divides (SPH-PORT-066).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct InterruptSource {
    /// The name of the source.
    pub name: String,
    /// The interrupt line of the processor that carries the source.
    pub line: u8,
    /// The bit of the source in the pending sources of the line, 0 to 31.
    pub bit: u8,
    /// The source number, which a manifest gives to a task as an interrupt.
    pub irq: u8,
}

/// A pin whose level can cause an effect outside the processor, with its inactive state
/// (SPH-PORT-054).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ControlledPin {
    /// The name, for the messages of the build.
    pub name: String,
    /// The GPIO port, as the chip layer names it, for example `gpioe`.
    pub port: String,
    /// The pin. The kernel build checks it against the pin count of its port (SPH-BLD-033).
    pub pin: u8,
    /// The inactive level: `low` or `high`.
    pub level: String,
    /// The pull that holds the inactive level: `none`, `up` or `down`.
    pub pull: String,
}

/// A pin on which the chip signals a fault, for example EOUT of a fault collection unit
/// (SPH-BLD-063). The kernel build of the chip layer checks the signal and the pin.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FaultPin {
    /// The fault signal, as the chip layer names it, for example `eout0`.
    pub signal: String,
    /// The GPIO port, as the chip layer names it, for example `pte`.
    pub port: String,
    /// The pin.
    pub pin: u8,
}

/// An output pin that a GPIO driver task drives, other than a chip select (SPH-PORT-104).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct OutputPin {
    /// The name, which a manifest uses to give the pin to a client.
    pub name: String,
    /// The GPIO port peripheral.
    pub port: String,
    /// The pin. The kernel build checks it against the pin count of its port (SPH-BLD-033).
    pub pin: u8,
    /// The initial level: `low` or `high`.
    pub level: String,
    /// The output type: `push-pull` or `open-drain`.
    pub output: String,
}

/// A board (SPH-PORT-021).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Board {
    /// The family that the board is a member of.
    pub family: String,
    /// The architecture layer.
    pub architecture: String,
    /// The chip layer.
    pub chip: String,
    /// The number of regions of the memory protection unit.
    pub mpu_regions: u8,
    /// The size in bytes from the base of the kernel code in which the boot ROM looks for the boot
    /// block of the chip, when it has one (SPH-BLD-032).
    #[serde(default)]
    pub boot_area: Option<u32>,
    /// True when the boot ROM reads the boot block at the base of the kernel code, so that the vector
    /// table follows it (SPH-BLD-040).
    #[serde(default)]
    pub boot_block_first: bool,
    /// True when the chip layer confines each bus master to its DMA buffers (SPH-BLD-046,
    /// SPH-PORT-076).
    #[serde(default)]
    pub dma_isolation: bool,
    /// The memory areas.
    #[serde(default)]
    pub memory: Vec<Memory>,
    /// The memory area of the kernel code.
    pub kernel_code: Area,
    /// The memory area of the kernel data.
    pub kernel_data: Area,
    /// The peripherals.
    #[serde(default, rename = "peripheral")]
    pub peripherals: Vec<BoardPeripheral>,
    /// The task memory areas of the product (SPH-PORT-111).
    #[serde(default, rename = "task_area")]
    pub task_areas: Vec<TaskArea>,
    /// The devices on the SPI buses (SPH-PORT-028).
    #[serde(default, rename = "spi_device")]
    pub spi_devices: Vec<SpiDevice>,
    /// The devices on the I2C buses (SPH-PORT-028).
    #[serde(default, rename = "i2c_device")]
    pub i2c_devices: Vec<I2cDevice>,
    /// The lines of the shared interrupt controllers (SPH-PORT-029).
    #[serde(default, rename = "interrupt_line")]
    pub interrupt_lines: Vec<InterruptLine>,
    /// The controlled pins (SPH-PORT-054).
    #[serde(default, rename = "controlled_pin")]
    pub controlled_pins: Vec<ControlledPin>,
    /// The pins on which the chip signals a fault (SPH-BLD-063).
    #[serde(default, rename = "fault_pin")]
    pub fault_pins: Vec<FaultPin>,
    /// The output pins that a GPIO driver task drives (SPH-PORT-104).
    #[serde(default, rename = "output_pin")]
    pub output_pins: Vec<OutputPin>,
    /// The peripherals that the safe-state operation stops, as the chip layer names them
    /// (SPH-PORT-054).
    #[serde(default)]
    pub safe_state_stops: Vec<String>,
    /// The interrupt of the doorbell of each core, for a board of more than one core (SPH-MC-011).
    #[serde(default)]
    pub doorbell_irq: Option<u8>,
    /// The sources of the interrupt lines that the board divides (SPH-PORT-066).
    #[serde(default, rename = "interrupt_source")]
    pub interrupt_sources: Vec<InterruptSource>,
    /// The kernel areas of each core other than core 0 (SPH-MC-043).
    #[serde(default, rename = "core")]
    pub cores: Vec<BoardCore>,
    /// The external oscillator of the chip, when the board has one (SPH-PORT-075).
    #[serde(default)]
    pub oscillator: Option<Oscillator>,
    /// The pins of the peripherals (SPH-PORT-070).
    #[serde(default, rename = "peripheral_pin")]
    pub peripheral_pins: Vec<PeripheralPin>,
    /// The end of the safe state of a debug build: `halt`, or `bootloader` for the ROM bootloader of
    /// the chip. `None` means `halt` (SPH-PORT-071).
    #[serde(default)]
    pub debug_safe_state: Option<String>,
    /// The support level of the board, from 0 to 3. `scripts/check_support.py` checks it; the build
    /// does not depend on it (SPH-PROC-040).
    #[serde(default)]
    pub support: Option<u8>,
    /// The support level that the project aims for, from 0 to 3. `scripts/check_support.py` checks
    /// it; the build does not depend on it (SPH-PROC-040).
    #[serde(default)]
    pub support_target: Option<u8>,
    /// True for a board that only a check uses. It states no support level and is not a target
    /// (SPH-PROC-040).
    #[serde(default)]
    pub fixture: bool,
}

/// A pin that connects a peripheral of the board to a signal (SPH-PORT-070). The keys are flat.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PeripheralPin {
    /// The peripheral, as the board declares it.
    pub peripheral: String,
    /// The GPIO port, as the chip layer names it, for example `gpiod`.
    pub port: String,
    /// The pin. The kernel build checks it against the pin count of its port (SPH-BLD-033).
    pub pin: u8,
    /// The alternate function of the pin.
    pub function: u8,
    /// The output stage: `push-pull` or `open-drain`.
    pub output: String,
}

/// The output stages of a pin of a peripheral (SPH-PORT-070).
const PIN_OUTPUTS: [&str; 2] = ["push-pull", "open-drain"];

/// The ends of the safe state of a debug build (SPH-PORT-071).
const DEBUG_SAFE_STATES: [&str; 2] = ["halt", "bootloader"];

/// The external oscillator of the chip (SPH-PORT-075).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Oscillator {
    /// The frequency in hertz.
    pub frequency_hz: u32,
    /// The mode: `crystal`, or `external` for a clock that another circuit drives.
    pub mode: String,
}

/// The modes of an external oscillator (SPH-PORT-075).
const OSCILLATOR_MODES: [&str; 2] = ["crystal", "external"];

/// Gives a message when the oscillator of a board states no frequency or a mode that is not known.
fn oscillator_error(oscillator: &Oscillator) -> Option<String> {
    if oscillator.frequency_hz == 0 {
        return Some(String::from("the oscillator states no frequency"));
    }
    if !OSCILLATOR_MODES.contains(&oscillator.mode.as_str()) {
        return Some(format!(
            "the oscillator states mode `{}`; the modes are `crystal` and `external`",
            oscillator.mode
        ));
    }
    None
}

/// The kernel areas of a core other than core 0 (SPH-MC-043). The keys are flat.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BoardCore {
    /// The index of the core, 1 or more.
    pub index: u8,
    /// The base of the kernel code area of the core.
    pub kernel_code_base: u32,
    /// The size of the kernel code area of the core in bytes.
    pub kernel_code_size: u32,
    /// The base of the kernel data area of the core.
    pub kernel_data_base: u32,
    /// The size of the kernel data area of the core in bytes.
    pub kernel_data_size: u32,
    /// The architecture layer of the core, when it is not the architecture layer of the board
    /// (SPH-PORT-067).
    #[serde(default)]
    pub architecture: Option<String>,
}

impl BoardCore {
    /// Gives the kernel code area of the core.
    pub fn kernel_code(&self) -> Area {
        Area {
            base: self.kernel_code_base,
            size: self.kernel_code_size,
        }
    }

    /// Gives the kernel data area of the core.
    pub fn kernel_data(&self) -> Area {
        Area {
            base: self.kernel_data_base,
            size: self.kernel_data_size,
        }
    }
}

impl Board {
    /// Gives the architecture layer of core `core`: the layer that the core states, or the layer of
    /// the board (SPH-PORT-067).
    pub fn architecture_of(&self, core: u8) -> &str {
        for entry in &self.cores {
            let Some(architecture) = &entry.architecture else {
                continue;
            };
            if entry.index == core {
                return architecture;
            }
        }
        &self.architecture
    }

    /// Gives an interrupt line by name.
    #[allow(
        clippy::manual_find,
        reason = "HA-NO-HIDDEN-DECISION: `find` would take a closure that decides"
    )]
    pub fn interrupt_line(&self, name: &str) -> Option<&InterruptLine> {
        for line in &self.interrupt_lines {
            if line.name == name {
                return Some(line);
            }
        }
        None
    }

    /// Gives the pins that the board states for the peripheral `name`, in the order of the
    /// declaration (SPH-PORT-070).
    pub fn pins_of(&self, name: &str) -> Vec<&PeripheralPin> {
        let mut pins = Vec::new();
        for entry in &self.peripheral_pins {
            if entry.peripheral == name {
                pins.push(entry);
            }
        }
        pins
    }

    /// Tells whether the safe state of a debug build ends in the ROM bootloader (SPH-PORT-071).
    pub fn debug_bootloader(&self) -> bool {
        self.debug_safe_state.as_deref() == Some("bootloader")
    }

    /// Gives a peripheral by name.
    #[allow(
        clippy::manual_find,
        reason = "HA-NO-HIDDEN-DECISION: `find` would take a closure that decides"
    )]
    pub fn peripheral(&self, name: &str) -> Option<&BoardPeripheral> {
        for peripheral in &self.peripherals {
            if peripheral.name == name {
                return Some(peripheral);
            }
        }
        None
    }

    /// Gives the task memory area of a name, or `None` (SPH-PORT-111).
    #[allow(
        clippy::manual_find,
        reason = "HA-NO-HIDDEN-DECISION: `find` would take a closure that decides"
    )]
    pub fn task_area(&self, name: &str) -> Option<&TaskArea> {
        for area in &self.task_areas {
            if area.name == name {
                return Some(area);
            }
        }
        None
    }
}

/// Parses a family declaration.
///
/// # Errors
///
/// Gives the parser message, which names an unknown or a missing key.
pub fn parse_family(text: &str) -> Result<Family, String> {
    let parsed = toml::from_str::<Family>(text);
    let Ok(family) = parsed else {
        return Err(message_of(parsed));
    };
    Ok(family)
}

/// Parses the declaration of a board in the directory of family `family`.
///
/// # Errors
///
/// Gives the parser message, or a message when the board names another family (SPH-PORT-022).
pub fn parse_board(text: &str, family: &str) -> Result<Board, String> {
    let parsed = toml::from_str::<Board>(text);
    let Ok(board) = parsed else {
        return Err(message_of(parsed));
    };
    if board.family != family {
        return Err(format!(
            "the board names family `{}` but is in the directory of family `{family}`",
            board.family
        ));
    }
    if let Some(message) = duplicate_pin(&board) {
        return Err(message);
    }
    if let Some(message) = part_error(&board) {
        return Err(message);
    }
    if let Some(end) = &board.debug_safe_state {
        if !DEBUG_SAFE_STATES.contains(&end.as_str()) {
            return Err(format!(
                "the board states `debug_safe_state = \"{end}\"`; the values are `halt` and `bootloader`"
            ));
        }
    }
    for peripheral in &board.peripherals {
        let detect = (&peripheral.card_detect_port, peripheral.card_detect_pin);
        if let (Some(_), None) = detect {
            return Err(format!(
                "peripheral `{}` states `card_detect_port` without `card_detect_pin`",
                peripheral.name
            ));
        }
        if let (None, Some(_)) = detect {
            return Err(format!(
                "peripheral `{}` states `card_detect_pin` without `card_detect_port`",
                peripheral.name
            ));
        }
        if let Some(message) = peripheral.link_error() {
            return Err(message);
        }
        if let Some(value @ 2..) = peripheral.vbus_detect {
            return Err(format!(
                "peripheral `{}` states `vbus_detect = {value}`; the value is 0 or 1",
                peripheral.name
            ));
        }
        if let Some(value @ 2..) = peripheral.read_only {
            return Err(format!(
                "peripheral `{}` states `read_only = {value}`; the value is 0 or 1",
                peripheral.name
            ));
        }
    }
    Ok(board)
}

/// Gives the message for the oscillator, the first pin of a peripheral or the first task memory area
/// that the board declares with a defect (SPH-PORT-075, SPH-BLD-037, SPH-BLD-062).
fn part_error(board: &Board) -> Option<String> {
    if let Some(oscillator) = &board.oscillator {
        if let Some(message) = oscillator_error(oscillator) {
            return Some(message);
        }
    }
    if let Some(message) = peripheral_pin_error(board) {
        return Some(message);
    }
    task_area_error(board)
}

/// @relation(SPH-BLD-062, SPH-PORT-111, scope=function)
/// Gives the message for the first task memory area that states a kind other than 0 or 1, that has
/// the name of a peripheral, or that shares a byte with a peripheral or another task memory area
/// (SPH-BLD-062).
fn task_area_error(board: &Board) -> Option<String> {
    for (index, area) in board.task_areas.iter().enumerate() {
        for (key, value) in [("safety", area.safety), ("read_only", area.read_only)] {
            if let Some(value @ 2..) = value {
                return Some(format!(
                    "task memory area `{}` states `{key} = {value}`; the value is 0 or 1",
                    area.name
                ));
            }
        }
        if board.peripheral(&area.name).is_some() {
            return Some(format!(
                "task memory area `{}` has the name of a peripheral",
                area.name
            ));
        }
        for peripheral in &board.peripherals {
            let other = Area {
                base: peripheral.base,
                size: peripheral.size,
            };
            if areas_share_a_byte(area.area(), other) {
                return Some(format!(
                    "task memory area `{}` shares a byte with peripheral `{}`",
                    area.name, peripheral.name
                ));
            }
        }
        for earlier in board.task_areas.iter().take(index) {
            if areas_share_a_byte(area.area(), earlier.area()) {
                return Some(format!(
                    "task memory area `{}` shares a byte with task memory area `{}`",
                    area.name, earlier.name
                ));
            }
        }
    }
    None
}

/// Tells whether two areas share a byte. An area of no bytes shares none.
pub(crate) fn areas_share_a_byte(first: Area, second: Area) -> bool {
    let first_end = u64::from(first.base) + u64::from(first.size);
    let second_end = u64::from(second.base) + u64::from(second.size);
    let empty = first.size == 0 || second.size == 0;
    !empty && u64::from(first.base) < second_end && u64::from(second.base) < first_end
}

/// Gives the message for the first pin of a peripheral that names a peripheral that the board does
/// not declare, that states an unknown output stage, or that names a pin that another entry names
/// (SPH-BLD-037).
fn peripheral_pin_error(board: &Board) -> Option<String> {
    for (index, entry) in board.peripheral_pins.iter().enumerate() {
        if board.peripheral(&entry.peripheral).is_none() {
            return Some(format!(
                "a pin names peripheral `{}`, which the board does not declare",
                entry.peripheral
            ));
        }
        if !PIN_OUTPUTS.contains(&entry.output.as_str()) {
            return Some(format!(
                "a pin of `{}` states output `{}`; the outputs are `push-pull` and `open-drain`",
                entry.peripheral, entry.output
            ));
        }
        for other in board.peripheral_pins.iter().skip(index.saturating_add(1)) {
            let same = entry.port == other.port && entry.pin == other.pin;
            if same {
                return Some(format!(
                    "pin {} of `{}` is a pin of `{}` and of `{}`",
                    entry.pin, entry.port, entry.peripheral, other.peripheral
                ));
            }
        }
    }
    None
}

/// Gives the message for the first two controlled pins that name one pin (SPH-BLD-031).
fn duplicate_controlled_pin(pins: &[ControlledPin]) -> Option<String> {
    for (index, first) in pins.iter().enumerate() {
        for second in pins.iter().skip(index.saturating_add(1)) {
            let same = first.port == second.port && first.pin == second.pin;
            if same {
                return Some(format!(
                    "controlled pins `{}` and `{}` name pin {} of `{}`",
                    first.name, second.name, first.pin, first.port
                ));
            }
        }
    }
    None
}

/// Gives the message for the first two controlled pins that name one pin (SPH-BLD-031), or else for
/// the first two fault pins that name one signal or one pin, or else for the first fault pin that
/// another pin of the board names (SPH-BLD-063).
fn duplicate_pin(board: &Board) -> Option<String> {
    let controlled = duplicate_controlled_pin(&board.controlled_pins);
    if controlled.is_some() {
        return controlled;
    }
    let fault = duplicate_fault_pin(&board.fault_pins);
    if fault.is_some() {
        return fault;
    }
    shared_fault_pin(board)
}

/// Gives each pin of the board other than a fault pin, as its port, its pin and the entry that names
/// it: each controlled pin, output pin, pin of a peripheral, chip select of an SPI device and card
/// detect switch of a peripheral.
fn other_pins(board: &Board) -> Vec<(&str, u8, String)> {
    let mut pins = Vec::new();
    for pin in &board.controlled_pins {
        pins.push((
            pin.port.as_str(),
            pin.pin,
            format!("controlled pin `{}`", pin.name),
        ));
    }
    for pin in &board.output_pins {
        pins.push((
            pin.port.as_str(),
            pin.pin,
            format!("output pin `{}`", pin.name),
        ));
    }
    for pin in &board.peripheral_pins {
        pins.push((
            pin.port.as_str(),
            pin.pin,
            format!("a pin of `{}`", pin.peripheral),
        ));
    }
    for device in &board.spi_devices {
        let owner = format!("the chip select of `{}`", device.name);
        pins.push((device.select_port.as_str(), device.select_pin, owner));
    }
    for peripheral in &board.peripherals {
        let detect = (&peripheral.card_detect_port, peripheral.card_detect_pin);
        if let (Some(port), Some(pin)) = detect {
            let owner = format!("the card detect switch of `{}`", peripheral.name);
            pins.push((port.as_str(), pin, owner));
        }
    }
    pins
}

/// Gives the message for the first fault pin that another pin of the board names (SPH-BLD-063). The
/// other function would write the pad and remove the fault signal from it.
fn shared_fault_pin(board: &Board) -> Option<String> {
    let others = other_pins(board);
    for fault in &board.fault_pins {
        for (port, pin, owner) in &others {
            let same = fault.port == *port && fault.pin == *pin;
            if same {
                return Some(format!(
                    "fault pin `{}` names pin {} of `{}`, which is also {owner}",
                    fault.signal, fault.pin, fault.port
                ));
            }
        }
    }
    None
}

/// Gives the message for the first two fault pins that name one signal or one pin (SPH-BLD-063).
fn duplicate_fault_pin(pins: &[FaultPin]) -> Option<String> {
    for (index, first) in pins.iter().enumerate() {
        for second in pins.iter().skip(index.saturating_add(1)) {
            if first.signal == second.signal {
                return Some(format!(
                    "the fault pins name signal `{}` twice",
                    first.signal
                ));
            }
            let same = first.port == second.port && first.pin == second.pin;
            if same {
                return Some(format!(
                    "fault pins `{}` and `{}` name pin {} of `{}`",
                    first.signal, second.signal, first.pin, first.port
                ));
            }
        }
    }
    None
}

fn message_of<T>(parsed: Result<T, toml::de::Error>) -> String {
    let Err(error) = parsed else {
        return String::new();
    };
    error.to_string()
}

/// The family of a system and the boards that its manifest names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalogue {
    /// The family name.
    pub family_name: String,
    /// The family.
    pub family: Family,
    /// Each board, with its name, in the order of the manifest.
    pub boards: Vec<(String, Board)>,
}

impl Catalogue {
    /// Reads the family and the named boards from the directory `root` (SPH-PORT-022).
    ///
    /// # Errors
    ///
    /// Gives one message for each file that cannot be read or parsed.
    pub fn load(root: &Path, family: &str, boards: &[String]) -> Result<Catalogue, Vec<String>> {
        let directory = root.join(family);
        let mut errors = Vec::new();
        let loaded = read_text(&directory.join(format!("{family}.toml")));
        let loaded = match_parsed(loaded, parse_family);
        let mut members = Vec::new();
        for name in boards {
            let path = directory.join(format!("{name}.toml"));
            let board = board_at(&path, family);
            let Ok(board) = board else {
                errors.push(board.err().unwrap_or_default());
                continue;
            };
            members.push((name.clone(), board));
        }
        let Ok(loaded) = loaded else {
            errors.insert(0, loaded.err().unwrap_or_default());
            return Err(errors);
        };
        if !errors.is_empty() {
            return Err(errors);
        }
        Ok(Catalogue {
            family_name: family.to_owned(),
            family: loaded,
            boards: members,
        })
    }
}

/// Reads one declaration file.
fn read_text(path: &Path) -> Result<(String, String), String> {
    let text = std::fs::read_to_string(path);
    let Ok(text) = text else {
        return Err(format!("{}: cannot read the file", path.display()));
    };
    Ok((path.display().to_string(), text))
}

/// Parses the text of a read file, and names the file in a message.
fn match_parsed<T>(
    read: Result<(String, String), String>,
    parse: fn(&str) -> Result<T, String>,
) -> Result<T, String> {
    let Ok((name, text)) = read else {
        return Err(read.err().unwrap_or_default());
    };
    let parsed = parse(&text);
    let Ok(value) = parsed else {
        return Err(format!("{name}: {}", parsed.err().unwrap_or_default()));
    };
    Ok(value)
}

/// Reads and parses the declaration of a board in the directory of `family`.
fn board_at(path: &Path, family: &str) -> Result<Board, String> {
    let read = read_text(path);
    let Ok((name, text)) = read else {
        return Err(read.err().unwrap_or_default());
    };
    let parsed = parse_board(&text, family);
    let Ok(board) = parsed else {
        return Err(format!("{name}: {}", parsed.err().unwrap_or_default()));
    };
    Ok(board)
}
