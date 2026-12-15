// @relation(SPH-BLD-001, SPH-STK-001, SPH-PORT-023, SPH-MC-002, SPH-MC-004, SPH-MC-043, SPH-BLD-043, SPH-BLD-045, SPH-STK-052, SPH-BLD-050, SPH-BLD-051, SPH-BLD-052, SPH-PORT-100, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The manifest format (SPH-BLD-001).
//!
//! [`Manifest::parse`] and the validation are functions of the text and the catalogue only, so
//! that a bounded proof reaches them. [`Manifest::load`] reads the files.

use crate::board::{Area, Catalogue};
use crate::validate::{ManifestError, validate};
use serde::Deserialize;
use std::path::Path;

/// The band of a task. The order from the highest band is safety, QM, unclaimed (SPH-STK-052).
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Band {
    /// A safety task.
    Safety,
    /// A quality-managed task.
    Qm,
    /// A task about whose code nothing is claimed.
    Unclaimed,
}

impl Band {
    /// The rank of the band: 0 is the highest.
    fn rank(self) -> u8 {
        if self == Band::Safety {
            return 0;
        }
        if self == Band::Qm {
            return 1;
        }
        2
    }

    /// Tells whether this band is above `other`.
    pub fn is_above(self, other: Band) -> bool {
        self.rank() < other.rank()
    }

    /// The name of the band in a message: `safety`, `QM` or `unclaimed`.
    pub fn label(self) -> &'static str {
        if self == Band::Safety {
            return "safety";
        }
        if self == Band::Qm {
            return "QM";
        }
        "unclaimed"
    }
}

/// The task memory and the region limit of a build, from the board family (SPH-PORT-023).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// True for the host port, which links one process.
    pub host: bool,
    /// The number of regions that one task may use, or 0 for a family without an MPU.
    pub region_limit: u8,
    /// True when the regions obey the PMSAv8 rules; false for the PMSAv7 rules (SPH-BLD-005).
    pub pmsav8: bool,
    /// The base address of task memory.
    pub ram_base: u32,
    /// The size of task memory in bytes.
    pub ram_size: u32,
    /// The base address of task code.
    pub flash_base: u32,
    /// The size of task code in bytes.
    pub flash_size: u32,
    /// The task data area of each core other than core 0: its index, base and size (SPH-MC-043).
    pub core_data: Vec<(u8, u32, u32)>,
    /// The memory that tasks of more than one core use: its base and size (SPH-MC-043).
    pub shared_data: Option<(u32, u32)>,
    /// The architecture facts of each core other than core 0 that differ from the family: its
    /// index, region limit, region rules and instruction set (SPH-PORT-067).
    pub core_rules: Vec<(u8, u8, Rules, String)>,
    /// The instruction set of core 0, the instruction set of the family.
    pub instruction_set: String,
}

/// The region rules of a core (SPH-BLD-005).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rules {
    /// A power-of-two size on its own alignment: ARMv7-M.
    Pmsav7,
    /// A size and a base in multiples of 32 bytes: ARMv8-M.
    Pmsav8,
    /// A power-of-two size on its own alignment, of the RISC-V physical memory protection unit.
    Napot,
}

impl Rules {
    /// Gives the rules of a name of a family declaration; an unknown name or `none` gives the PMSAv7
    /// shapes, which a family without a memory protection unit does not use.
    pub fn of(name: &str) -> Rules {
        if name == "pmsav8" {
            return Rules::Pmsav8;
        }
        if name == "napot" {
            return Rules::Napot;
        }
        Rules::Pmsav7
    }
}

impl Target {
    /// Gives the target of a family.
    pub fn of(catalogue: &Catalogue) -> Target {
        let family = &catalogue.family;
        Target {
            host: family.instruction_set == "host",
            region_limit: family.task_regions,
            pmsav8: family.region_rules == "pmsav8",
            ram_base: family.task_data.base,
            ram_size: family.task_data.size,
            flash_base: family.task_code.base,
            flash_size: family.task_code.size,
            core_data: core_data_of(family),
            shared_data: shared_data_of(family),
            core_rules: core_rules_of(family),
            instruction_set: family.instruction_set.clone(),
        }
    }

    /// Gives the region limit of core `core` (SPH-PORT-068).
    pub fn region_limit_of(&self, core: u8) -> u8 {
        for (index, limit, _, _) in &self.core_rules {
            if *index == core {
                return *limit;
            }
        }
        self.region_limit
    }

    /// Gives the region rules of core `core` (SPH-PORT-068).
    pub fn rules_of(&self, core: u8) -> Rules {
        for (index, _, rules, _) in &self.core_rules {
            if *index == core {
                return *rules;
            }
        }
        if self.pmsav8 {
            return Rules::Pmsav8;
        }
        Rules::Pmsav7
    }

    /// Gives the instruction set of core `core` (SPH-PORT-068).
    pub fn instruction_set_of(&self, core: u8) -> &str {
        for (index, _, _, instruction_set) in &self.core_rules {
            if *index == core {
                return instruction_set;
            }
        }
        &self.instruction_set
    }

    /// Gives the base and the size of the task data area of core `core`, or `None` for a core that
    /// the family does not have (SPH-MC-043).
    pub fn data_of(&self, core: u8) -> Option<(u32, u32)> {
        if core == 0 {
            return Some((self.ram_base, self.ram_size));
        }
        for (index, base, size) in &self.core_data {
            if *index == core {
                return Some((*base, *size));
            }
        }
        None
    }

    /// Gives the number of cores of the family.
    pub fn core_count(&self) -> usize {
        self.core_data.len().saturating_add(1)
    }
}

fn core_data_of(family: &crate::board::Family) -> Vec<(u8, u32, u32)> {
    let mut areas = Vec::new();
    for core in &family.cores {
        areas.push((core.index, core.task_data_base, core.task_data_size));
    }
    areas
}

fn core_rules_of(family: &crate::board::Family) -> Vec<(u8, u8, Rules, String)> {
    let mut rules = Vec::new();
    for core in &family.cores {
        let Some(arch) = family.arch_of(core.index) else {
            continue;
        };
        rules.push((
            core.index,
            arch.task_regions,
            Rules::of(&arch.region_rules),
            arch.instruction_set,
        ));
    }
    rules
}

fn shared_data_of(family: &crate::board::Family) -> Option<(u32, u32)> {
    let Some(area) = family.shared_data else {
        return None;
    };
    Some((area.base, area.size))
}

/// One task.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Task {
    /// The name: 1 to 16 ASCII bytes.
    pub name: String,
    /// The full path of the type that implements the task trait, for example
    /// `crate::tasks::Sensor` (SPH-PORT-093, SPH-BLD-047).
    pub entry: String,
    /// The band.
    pub band: Band,
    /// The priority. 0 is the highest.
    pub priority: u8,
    /// The budget of one activation in microseconds.
    pub budget_us: u32,
    /// The period in microseconds (SPH-KRN-052).
    pub period_us: u32,
    /// The processor time that the task may use in one period, in microseconds (SPH-KRN-052).
    pub period_budget_us: u32,
    /// The stack size in bytes.
    pub stack_bytes: u32,
    /// The size of code in bytes, for the region plan.
    #[serde(default = "default_code_bytes")]
    pub code_bytes: u32,
    /// The size of the initialised and zero-initialised data of the task in bytes. The data region
    /// holds this data and the stack.
    #[serde(default)]
    pub data_bytes: u32,
    /// The base of the code region, when the manifest pins it (SPH-BLD-012).
    #[serde(default)]
    pub code_base: Option<u32>,
    /// The base of the data region, when the manifest pins it (SPH-BLD-012).
    #[serde(default)]
    pub data_base: Option<u32>,
    /// N of the restart policy of a QM task: the most restarts in one window (SPH-SUP-003). A QM task
    /// shall declare it and a safety task shall not (SPH-BLD-002), so it has no default. The keys are
    /// flat so manifests stay in the strict TOML subset.
    #[serde(default)]
    pub restart_times: Option<u8>,
    /// T of the restart policy in seconds, for a finite window.
    #[serde(default)]
    pub restart_within_s: Option<u32>,
    /// `"forever"`, for an unbounded window.
    #[serde(default)]
    pub restart_within: Option<String>,
    /// The tasks it may send to.
    #[serde(default)]
    pub sends_to: Vec<String>,
    /// The tasks it may post to.
    #[serde(default)]
    pub posts_to: Vec<String>,
    /// The privileged calls of the task: `fault_report`, `task_state` and `self_test` (SPH-BLD-023,
    /// SPH-BLD-052).
    #[serde(default)]
    pub grants: Vec<String>,
    /// The privileged calls of the task in a debug build only (SPH-BLD-023).
    #[serde(default)]
    pub debug_grants: Vec<String>,
    /// The opening of the watch window after a check-in, in tenths of a second (SPH-BLD-024).
    #[serde(default)]
    pub watch_min_ds: Option<u16>,
    /// The closing of the watch window after a check-in, in tenths of a second (SPH-BLD-024).
    #[serde(default)]
    pub watch_max_ds: Option<u16>,
    /// The SHA-256 of the task executable, as 64 hexadecimal digits, when the manifest pins it.
    #[serde(default)]
    pub sha256: Option<String>,
    /// The core that runs the task, 0 for the first core (SPH-MC-002).
    #[serde(default)]
    pub core: u8,
    /// The health policy of the task, or `None` for a task that does not report its health to the
    /// health task (SPH-BLD-050).
    #[serde(default)]
    pub health: Option<HealthPolicy>,
    /// The tasks that may ask this task for a destructive test (SPH-BLD-051).
    #[serde(default)]
    pub destructive_test_from: Vec<String>,
    /// True when the data region of the task holds a secret, which the safe state sets to zero
    /// (SPH-PORT-100). No region is secret by default.
    #[serde(default)]
    pub secret: bool,
}

/// The health policy of a task (SPH-BLD-050, SPH-SUP-032).
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum HealthPolicy {
    /// A failure is a fault of the task.
    Fault,
    /// A failure is only recorded.
    Record,
}

fn default_code_bytes() -> u32 {
    16 * 1024
}

/// The value of `restart_within` for an unbounded window.
pub const FOREVER: &str = "forever";

/// The grant of the fault report (SPH-KRN-080).
pub const FAULT_REPORT: &str = "fault_report";
/// The grant of the task state query (SPH-KRN-081).
pub const TASK_STATE: &str = "task_state";
/// The grant of the self-test step call (SPH-SHIM-060, SPH-BLD-052).
pub const SELF_TEST: &str = "self_test";

/// Gives the grant bits of a list of grant names.
fn bits_of(grants: &[String]) -> u8 {
    let mut bits = 0;
    for grant in grants {
        if grant == FAULT_REPORT {
            bits |= hs_sophron_table::GRANT_FAULT_REPORT;
        }
        if grant == TASK_STATE {
            bits |= hs_sophron_table::GRANT_TASK_STATE;
        }
        if grant == SELF_TEST {
            bits |= hs_sophron_table::GRANT_SELF_TEST;
        }
    }
    bits
}

impl Task {
    /// Gives the grant bits of the task record for a debug build or a release build (SPH-BLD-023).
    /// Validation refuses an unknown grant.
    pub fn grant_bits(&self, debug_build: bool) -> u8 {
        let mut bits = bits_of(&self.grants);
        if debug_build {
            bits |= bits_of(&self.debug_grants);
        }
        bits
    }

    /// N of the restart policy for the task record, or 0 for a task without one (SPH-SUP-003).
    pub fn restart_times(&self) -> u8 {
        self.restart_times.unwrap_or(0)
    }

    /// T of the restart policy in seconds for the task record: 0 for an unbounded window, for N of
    /// 0, and for a task without a policy (SPH-SUP-004). Validation refuses every other form before
    /// this runs.
    pub fn restart_window_s(&self) -> u32 {
        self.restart_within_s.unwrap_or(0)
    }
}

/// One cell or ring.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    /// The name, a Rust identifier.
    pub name: String,
    /// The full path of the value type, for example `u64` or `crate::types::Reading`.
    pub value_type: String,
    /// The size of the value in 32-bit words.
    pub words: u32,
    /// The slot count for a ring, absent for a cell.
    #[serde(default)]
    pub slots: Option<u32>,
    /// The base of the cell region, when the manifest pins it (SPH-BLD-012). Each task that uses
    /// the cell holds this address, so a pinned task pins its cells too.
    #[serde(default)]
    pub base: Option<u32>,
    /// The writer task.
    pub writer: String,
    /// The reader tasks.
    pub readers: Vec<String>,
}

/// One DMA buffer of a task (SPH-BLD-018).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DmaBuffer {
    /// The name, a Rust identifier.
    pub name: String,
    /// The owner task.
    pub owner: String,
    /// The size in bytes.
    pub bytes: u32,
    /// The bus master that reads or writes it, as the family names it.
    pub master: String,
}

/// A client of a block driver task, with its range of blocks (SPH-BLD-029).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BlockClient {
    /// The block driver task.
    pub driver: String,
    /// The client task.
    pub client: String,
    /// The first block of the range of the client.
    pub first_block: u32,
    /// The number of blocks of the range.
    pub blocks: u32,
}

/// A block buffer that a client and its block driver task share (SPH-BLD-030).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BlockBuffer {
    /// The name, a Rust identifier.
    pub name: String,
    /// The block driver task.
    pub driver: String,
    /// The client task.
    pub client: String,
    /// The number of blocks of 512 bytes that the buffer holds.
    pub blocks: u32,
    /// The bus master of the device of the driver that moves blocks into the buffer, as the family
    /// names it, or none when the driver copies them.
    #[serde(default)]
    pub master: Option<String>,
}

impl BlockBuffer {
    /// The size of the buffer in bytes.
    pub fn bytes(&self) -> u32 {
        self.blocks.saturating_mul(512)
    }
}

/// The network address of a system (SPH-BLD-043).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Network {
    /// The IPv4 address with its prefix length, for example `192.168.77.2/24`.
    pub address: String,
}

impl Network {
    /// Gives the four bytes of the address and the prefix length, or `None` when the text is not
    /// four decimal bytes, a `/` and a prefix length from 0 to 32 (SPH-BLD-043).
    pub fn parts(&self) -> Option<([u8; 4], u8)> {
        let Some((address, prefix)) = self.address.split_once('/') else {
            return None;
        };
        let Some(prefix) = decimal_of(prefix) else {
            return None;
        };
        if prefix > 32 {
            return None;
        }
        let fields: Vec<&str> = address.split('.').collect();
        if fields.len() != 4 {
            return None;
        }
        let mut bytes = [0u8; 4];
        for (byte, field) in bytes.iter_mut().zip(fields) {
            let Some(value) = decimal_of(field) else {
                return None;
            };
            *byte = value;
        }
        Some((bytes, prefix))
    }
}

/// Gives the value of a decimal byte with no sign, no leading zero and no other character.
fn decimal_of(text: &str) -> Option<u8> {
    let mut digits = true;
    for byte in text.bytes() {
        digits &= byte.is_ascii_digit();
    }
    let leading_zero = text.len() > 1 && text.starts_with('0');
    if text.is_empty() || !digits || leading_zero {
        return None;
    }
    text.parse().ok()
}

/// The identity of the image of a system, for its image metadata record (SPH-BLD-009).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ImageIdentity {
    /// The image name.
    pub name: String,
    /// The image version.
    pub version: String,
    /// The source revision: a git commit as 40 hexadecimal digits.
    pub revision: String,
    /// The security version: an unsigned 32-bit number that a rollback check compares with a
    /// minimum (SPH-LIB-IMG-010).
    pub security_version: u32,
}

/// One interrupt.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Irq {
    /// The interrupt number.
    pub irq: u8,
    /// The owner task.
    pub owner: String,
    /// The notification bit index, 0 to 30.
    pub bit: u8,
}

/// The kernel instance of a core other than core 0 (SPH-MC-004). The keys are flat.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Core {
    /// The index of the core, 1 or more.
    pub index: u8,
    /// The supervisor task of the kernel instance of the core.
    pub supervisor: String,
}

/// What the kernel executable of one board needs from its declaration (SPH-PORT-024).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KernelBoard {
    /// The board name.
    pub name: String,
    /// The architecture layer.
    pub architecture: String,
    /// The chip layer.
    pub chip: String,
    /// The memory area of the kernel code.
    pub code: Area,
    /// The memory area of the kernel data.
    pub data: Area,
    /// The controlled pins (SPH-PORT-054).
    pub controlled_pins: Vec<crate::board::ControlledPin>,
    /// The pins on which the chip signals a fault (SPH-BLD-063).
    pub fault_pins: Vec<crate::board::FaultPin>,
    /// The peripherals that the safe-state operation stops (SPH-PORT-054).
    pub safe_state_stops: Vec<String>,
    /// The boot area of the chip (SPH-BLD-032).
    pub boot_area: Option<u32>,
    /// True when the boot block is at the base of the kernel code (SPH-BLD-040).
    pub boot_block_first: bool,
    /// True when the chip layer confines each bus master to its DMA buffers (SPH-BLD-046).
    pub dma_isolation: bool,
    /// The external oscillator of the chip (SPH-PORT-075).
    pub oscillator: Option<crate::board::Oscillator>,
    /// True when the safe state of a debug build ends in the ROM bootloader (SPH-PORT-071).
    pub debug_bootloader: bool,
    /// The kernel areas of each core other than core 0: its index, its code area and its data area
    /// (SPH-MC-043).
    pub cores: Vec<(u8, Area, Area)>,
    /// The task memory areas of the board, with their kinds (SPH-PORT-111).
    pub task_areas: Vec<crate::board::TaskArea>,
}

impl KernelBoard {
    /// Gives the kernel code area and the kernel data area of core `core`, or `None` for a core that
    /// the board does not declare.
    pub fn areas_of(&self, core: u8) -> Option<(Area, Area)> {
        if core == 0 {
            return Some((self.code, self.data));
        }
        for (index, code, data) in &self.cores {
            if *index == core {
                return Some((*code, *data));
            }
        }
        None
    }
}

/// Gives the kernel facts of each board of a catalogue, in the order of the manifest.
fn kernel_boards(catalogue: &Catalogue) -> Vec<KernelBoard> {
    let mut boards = Vec::new();
    for (name, board) in &catalogue.boards {
        let mut cores = Vec::new();
        for core in &board.cores {
            cores.push((core.index, core.kernel_code(), core.kernel_data()));
        }
        boards.push(KernelBoard {
            name: name.clone(),
            architecture: board.architecture.clone(),
            chip: board.chip.clone(),
            code: board.kernel_code,
            data: board.kernel_data,
            controlled_pins: board.controlled_pins.clone(),
            fault_pins: board.fault_pins.clone(),
            safe_state_stops: board.safe_state_stops.clone(),
            boot_area: board.boot_area,
            boot_block_first: board.boot_block_first,
            dma_isolation: board.dma_isolation,
            oscillator: board.oscillator.clone(),
            debug_bootloader: board.debug_bootloader(),
            cores,
            task_areas: board.task_areas.clone(),
        });
    }
    boards
}

/// One peripheral that a task owns. The base and the size come from the board declarations
/// (SPH-PORT-021).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peripheral {
    /// The name, as the board declarations give it.
    pub name: String,
    /// The base address.
    pub base: u32,
    /// The size in bytes.
    pub size: u32,
    /// The owner task.
    pub owner: String,
    /// The kind of bus master that the peripheral holds, from the board declaration.
    pub bus_master: Option<String>,
    /// The VBUS sensing of a USB peripheral, from the board declaration (SPH-BLD-022).
    pub vbus_detect: Option<bool>,
    /// The card detect switch of a card controller: its port, with the base and the size of the
    /// port, and its pin (SPH-BLD-025).
    pub card_detect: Option<CardDetect>,
    /// The polling period in microseconds, for a driver that learns the end of an operation from
    /// its timer (SPH-BLD-028).
    pub poll_us: Option<u32>,
    /// The interrupt that the boards declare for the peripheral.
    pub irq: Option<u8>,
    /// The pins that the boards state for the peripheral (SPH-PORT-070).
    pub pins: Vec<crate::board::PeripheralPin>,
    /// For the doorbell of a core, the core that a write to it interrupts (SPH-MC-011).
    pub rings_core: Option<u8>,
    /// The link of a network peripheral, from the board declarations (SPH-BLD-045).
    pub link: Option<crate::board::Link>,
    /// True when the board declarations state the peripheral read-only (SPH-BLD-059), or the task
    /// memory area read-only (SPH-PORT-111).
    pub read_only: bool,
    /// True when the name is a task memory area of the boards, not a peripheral of the chip layer
    /// (SPH-PORT-111).
    pub task_area: bool,
    /// True when the task memory area is an area of a safety task (SPH-PORT-111).
    pub safety_area: bool,
}

/// The card detect switch of a card controller (SPH-BLD-025).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardDetect {
    /// The GPIO port, as the board declaration names it.
    pub port: String,
    /// The base address of the port.
    pub base: u32,
    /// The size of the port in bytes.
    pub size: u32,
    /// The pin, below the pin count of the port that the chip layer gives (SPH-BLD-033).
    pub pin: u8,
}

/// One peripheral as the manifest writes it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct RawPeripheral {
    name: String,
    owner: String,
    #[serde(default)]
    poll_us: Option<u32>,
}

/// The parsed manifest, as written.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    family: String,
    boards: Vec<String>,
    #[serde(default)]
    image: Option<ImageIdentity>,
    #[serde(default)]
    network: Option<Network>,
    supervisor: String,
    #[serde(default)]
    monitor: Option<String>,
    #[serde(default)]
    watchdog: Option<String>,
    #[serde(default)]
    health: Option<String>,
    fault_bit: u8,
    #[serde(default, rename = "task")]
    tasks: Vec<Task>,
    #[serde(default, rename = "cell")]
    cells: Vec<Cell>,
    #[serde(default, rename = "irq")]
    irqs: Vec<Irq>,
    #[serde(default, rename = "peripheral")]
    peripherals: Vec<RawPeripheral>,
    #[serde(default, rename = "interrupt_line")]
    lines: Vec<crate::devices::RawLine>,
    #[serde(default, rename = "output_pin")]
    outputs: Vec<crate::devices::RawOutputPin>,
    #[serde(default, rename = "dma_buffer")]
    dma_buffers: Vec<DmaBuffer>,
    #[serde(default, rename = "block_client")]
    block_clients: Vec<BlockClient>,
    #[serde(default, rename = "block_buffer")]
    block_buffers: Vec<BlockBuffer>,
    #[serde(default, rename = "core")]
    cores: Vec<Core>,
}

/// The family and the boards that a manifest names, before the catalogue is read.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
struct Names {
    family: String,
    boards: Vec<String>,
}

/// A manifest that obeys every rule of SPH-BLD-002.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// The board family.
    pub family: String,
    /// The identity of the image, for the image metadata record (SPH-BLD-009).
    pub image: Option<ImageIdentity>,
    /// The network address of the system, for the task that owns `eth` (SPH-BLD-043).
    pub network: Option<Network>,
    /// The SHA-256 of the manifest text (SPH-BLD-009).
    pub manifest_sha256: [u8; 32],
    /// The boards, in the order of the manifest, with what their kernel executables need.
    pub boards: Vec<KernelBoard>,
    /// The task memory and the region limit of the family.
    pub target: Target,
    /// The supervisor task name.
    pub supervisor: String,
    /// The task that reads the status block of the system monitor, or `None` for a system without
    /// a monitor (SPH-DBG-061).
    pub monitor: Option<String>,
    /// The watchdog task, or `None` for a system without one (SPH-BLD-024).
    pub watchdog: Option<String>,
    /// The health task, or `None` for a system without one (SPH-BLD-050).
    pub health: Option<String>,
    /// The fault notification bit index.
    pub fault_bit: u8,
    /// The tasks, in the order of the manifest. The order is the task index.
    pub tasks: Vec<Task>,
    /// The cells and rings.
    pub cells: Vec<Cell>,
    /// The interrupts.
    pub irqs: Vec<Irq>,
    /// The peripherals.
    pub peripherals: Vec<Peripheral>,
    /// The devices on the buses of the tasks (SPH-PORT-028).
    pub devices: crate::devices::Devices,
    /// The lines of the shared interrupt controllers that tasks own (SPH-BLD-021).
    pub lines: Vec<crate::devices::SystemLine>,
    /// The output pins of the board, with their drivers and clients (SPH-BLD-058).
    pub outputs: Vec<crate::devices::SystemOutputPin>,
    /// The DMA buffers of the tasks (SPH-BLD-018).
    pub dma_buffers: Vec<DmaBuffer>,
    /// The clients of the block driver tasks (SPH-BLD-029).
    pub block_clients: Vec<BlockClient>,
    /// The block buffers that a client and its block driver task share (SPH-BLD-030).
    pub block_buffers: Vec<BlockBuffer>,
    /// The bus masters that reach the task data area (SPH-PORT-043).
    pub dma_masters: Vec<String>,
    /// True when the build is a debug build. The build script gives it; a parsed manifest is a
    /// release build (SPH-BLD-023).
    pub debug_build: bool,
    /// The kernel instance of each core other than core 0 (SPH-MC-004).
    pub cores: Vec<Core>,
    /// The interrupt of the doorbell of each core, from the boards (SPH-MC-011).
    pub doorbell_irq: Option<u8>,
    /// The sources of the divided interrupt lines, from the first board (SPH-PORT-066).
    pub interrupt_sources: Vec<crate::board::InterruptSource>,
}

/// One page of the status block of the system monitor.
const MONITOR_PAGE_BYTES: u32 = 4096;

/// The devices, the interrupt lines and the output pins of a system, with one message for each
/// defect of their wiring (SPH-BLD-015, SPH-BLD-016, SPH-BLD-021, SPH-BLD-058).
fn resolve_wiring(
    raw: &RawManifest,
    catalogue: &Catalogue,
    peripherals: &[Peripheral],
) -> (
    crate::devices::Devices,
    Vec<crate::devices::SystemLine>,
    Vec<crate::devices::SystemOutputPin>,
    Vec<String>,
) {
    let (devices, mut errors) = crate::devices::resolve(catalogue, peripherals);
    let (lines, line_errors) = crate::devices::resolve_lines(catalogue, &raw.lines);
    errors.extend(line_errors);
    crate::devices::check_line_pins(&lines, &devices, &mut errors);
    crate::devices::check_grant_directions(&devices, &raw.tasks, &mut errors);
    let (outputs, output_errors) =
        crate::devices::resolve_outputs(catalogue, peripherals, &raw.outputs);
    errors.extend(output_errors);
    crate::devices::check_output_pins(&outputs, catalogue, &mut errors);
    crate::devices::check_output_directions(&outputs, &raw.tasks, &mut errors);
    (devices, lines, outputs, errors)
}

impl Manifest {
    /// Gives the source of the divided interrupt line that has number `irq`, or `None` (SPH-PORT-066).
    #[allow(
        clippy::manual_find,
        reason = "HA-NO-HIDDEN-DECISION: `find` would take a closure that decides"
    )]
    pub fn interrupt_source(&self, irq: u8) -> Option<&crate::board::InterruptSource> {
        for source in &self.interrupt_sources {
            if source.irq == irq {
                return Some(source);
            }
        }
        None
    }

    /// Gives the manifest for a debug build when `debug_build` is true, else for a release build.
    #[must_use]
    pub fn with_debug_build(mut self, debug_build: bool) -> Manifest {
        self.debug_build = debug_build;
        self
    }

    /// Gives the manifest for the profile of the build script that calls it: a debug build when
    /// Cargo builds the package in a profile with the `debug` base, else a release build
    /// (SPH-BLD-023).
    #[must_use]
    pub fn for_cargo_profile(self) -> Manifest {
        let profile = std::env::var("PROFILE").unwrap_or_default();
        self.with_debug_build(profile == "debug")
    }

    /// Reads a manifest file, and the declarations of its family and boards from the `boards`
    /// directory of the nearest parent directory that holds one (SPH-PORT-022).
    ///
    /// # Errors
    ///
    /// Gives every defect found, each with a message that names it.
    pub fn load(path: &Path) -> Result<Manifest, Vec<ManifestError>> {
        let text = std::fs::read_to_string(path);
        let Ok(text) = text else {
            return Err(vec![ManifestError::Syntax(format!(
                "{}: cannot read the file",
                path.display()
            ))]);
        };
        let names = toml::from_str::<Names>(&text);
        let names = match_raw(names);
        let Ok(names) = names else {
            return Err(vec![ManifestError::Syntax(names.err().unwrap_or_default())]);
        };
        let Some(root) = boards_root(path) else {
            return Err(vec![ManifestError::Syntax(format!(
                "{}: no `boards` directory in a parent directory",
                path.display()
            ))]);
        };
        let catalogue = Catalogue::load(&root, &names.family, &names.boards);
        let Ok(catalogue) = catalogue else {
            let mut errors = Vec::new();
            for message in catalogue.err().unwrap_or_default() {
                errors.push(ManifestError::Syntax(message));
            }
            return Err(errors);
        };
        Manifest::parse(&text, &catalogue)
    }

    /// Parses and validates a manifest against the declarations of its family and boards.
    ///
    /// # Errors
    ///
    /// Gives every defect found, each with a message that names it.
    pub fn parse(text: &str, catalogue: &Catalogue) -> Result<Manifest, Vec<ManifestError>> {
        let parsed = toml::from_str::<RawManifest>(text);
        let raw = match_raw(parsed);
        let Ok(raw) = raw else {
            return Err(vec![ManifestError::Syntax(raw.err().unwrap_or_default())]);
        };
        let names_match =
            raw.family == catalogue.family_name && raw.boards == board_names(catalogue);
        if !names_match {
            return Err(vec![ManifestError::Rule(String::from(
                "the family and the boards of the manifest are not those of the declarations",
            ))]);
        }
        let (peripherals, mut errors) = resolve_peripherals(&raw.peripherals, catalogue);
        let (devices, lines, outputs, device_errors) =
            resolve_wiring(&raw, catalogue, &peripherals);
        for message in device_errors {
            errors.push(ManifestError::Rule(message));
        }
        for message in check_line_irqs(&raw.irqs, &lines) {
            errors.push(ManifestError::Rule(message));
        }
        let irqs = raw.irqs;
        let manifest = Manifest {
            family: raw.family,
            image: raw.image,
            network: raw.network,
            manifest_sha256: sha256_of(text),
            boards: kernel_boards(catalogue),
            target: Target::of(catalogue),
            supervisor: raw.supervisor,
            monitor: raw.monitor,
            watchdog: raw.watchdog,
            health: raw.health,
            fault_bit: raw.fault_bit,
            tasks: raw.tasks,
            cells: raw.cells,
            irqs,
            peripherals,
            devices,
            lines,
            outputs,
            dma_buffers: raw.dma_buffers,
            block_clients: raw.block_clients,
            block_buffers: raw.block_buffers,
            dma_masters: catalogue.family.dma_masters.clone(),
            debug_build: false,
            cores: raw.cores,
            doorbell_irq: doorbell_irq_of(catalogue),
            interrupt_sources: interrupt_sources_of(catalogue),
        };
        errors.extend(validate(&manifest, catalogue));
        if errors.is_empty() {
            return Ok(manifest);
        }
        Err(errors)
    }

    /// Gives the notification bit of the timer of a task: the lowest bit that no interrupt of the
    /// task uses and that is not the fault bit, or `None` when no bit is free (SPH-BLD-017).
    pub fn timer_bit(&self, task: &Task) -> Option<u8> {
        for bit in 0..31_u8 {
            let fault = bit == self.fault_bit;
            let mut taken = fault;
            for irq in &self.irqs {
                let ours = irq.owner == task.name && irq.bit == bit;
                taken = taken || ours;
            }
            if !taken {
                return Some(bit);
            }
        }
        None
    }

    /// Gives the notification bit of the check-in of the supervisor to the watchdog task: the
    /// lowest bit of the watchdog task that no interrupt of it, its timer and the fault bit use, or
    /// `None` without a watchdog task or a free bit (SPH-BLD-024).
    pub fn check_in_bit(&self) -> Option<u8> {
        let Some(name) = &self.watchdog else {
            return None;
        };
        let Some(watchdog) = self.task(name) else {
            return None;
        };
        let timer = self.timer_bit(watchdog);
        for bit in 0..31_u8 {
            let mut taken = bit == self.fault_bit || Some(bit) == timer;
            for irq in &self.irqs {
                let ours = irq.owner == watchdog.name && irq.bit == bit;
                taken = taken || ours;
            }
            if !taken {
                return Some(bit);
            }
        }
        None
    }

    /// Gives the supervisor of core `core`: the supervisor of the manifest for core 0, else the
    /// supervisor of its core entry (SPH-MC-004).
    pub fn supervisor_of(&self, core: u8) -> Option<&str> {
        if core == 0 {
            return Some(&self.supervisor);
        }
        for entry in &self.cores {
            if entry.index == core {
                return Some(&entry.supervisor);
            }
        }
        None
    }

    /// Gives each core that runs a task, in order. A core of the family that runs no task stays in
    /// the boot ROM, and the build writes no kernel for it (SPH-MC-001).
    ///
    /// @relation(SPH-MC-001, scope=function)
    pub fn active_cores(&self) -> Vec<u8> {
        let mut cores = std::collections::BTreeSet::new();
        cores.insert(0);
        for task in &self.tasks {
            cores.insert(task.core);
        }
        cores.into_iter().collect()
    }

    /// Gives the core of a task by name, or `None` for an unknown task.
    pub fn core_of(&self, name: &str) -> Option<u8> {
        let Some(task) = self.task(name) else {
            return None;
        };
        Some(task.core)
    }

    /// Gives the cores of the tasks that write and read a cell.
    pub fn cell_cores(&self, cell: &Cell) -> std::collections::BTreeSet<u8> {
        let mut cores = std::collections::BTreeSet::new();
        for name in std::iter::once(&cell.writer).chain(cell.readers.iter()) {
            if let Some(core) = self.core_of(name) {
                cores.insert(core);
            }
        }
        cores
    }

    /// Gives the part of the manifest that the kernel of core `core` runs: its tasks, in manifest
    /// order, with their interrupts, peripherals and buffers, each cell that one of its tasks uses,
    /// and its supervisor (SPH-MC-002). The view is not validated again: a cell of two cores names
    /// a task of another core.
    pub fn for_core(&self, core: u8) -> Manifest {
        let mut view = self.clone();
        let mut tasks = Vec::new();
        for task in &self.tasks {
            if task.core == core {
                tasks.push(task.clone());
            }
        }
        view.tasks = tasks;
        view.supervisor = String::from(self.supervisor_of(core).unwrap_or(""));
        if core != 0 {
            view.monitor = None;
            view.watchdog = None;
            view.health = None;
        }
        self.keep_hardware_of(core, &mut view);
        self.keep_buffers_of(core, &mut view);
        let mut cells = Vec::new();
        for cell in &self.cells {
            if self.cell_cores(cell).contains(&core) {
                cells.push(cell.clone());
            }
        }
        view.cells = cells;
        view
    }

    /// Keeps in `view` the interrupts, the peripherals and the interrupt lines of the tasks of core
    /// `core`.
    fn keep_hardware_of(&self, core: u8, view: &mut Manifest) {
        view.irqs.clear();
        for irq in &self.irqs {
            if self.core_of(&irq.owner) == Some(core) {
                view.irqs.push(irq.clone());
            }
        }
        view.peripherals.clear();
        for peripheral in &self.peripherals {
            if self.core_of(&peripheral.owner) == Some(core) {
                view.peripherals.push(peripheral.clone());
            }
        }
        view.lines.clear();
        for line in &self.lines {
            if self.core_of(&line.owner) == Some(core) {
                view.lines.push(line.clone());
            }
        }
    }

    /// Keeps in `view` the DMA buffers, the block clients and the block buffers of the tasks of core
    /// `core`.
    fn keep_buffers_of(&self, core: u8, view: &mut Manifest) {
        view.dma_buffers.clear();
        for buffer in &self.dma_buffers {
            if self.core_of(&buffer.owner) == Some(core) {
                view.dma_buffers.push(buffer.clone());
            }
        }
        view.block_clients.clear();
        for entry in &self.block_clients {
            if self.core_of(&entry.client) == Some(core) {
                view.block_clients.push(entry.clone());
            }
        }
        view.block_buffers.clear();
        for buffer in &self.block_buffers {
            if self.core_of(&buffer.client) == Some(core) {
                view.block_buffers.push(buffer.clone());
            }
        }
    }

    /// Gives the index of a task by name.
    pub fn task_index(&self, name: &str) -> Option<usize> {
        for (index, task) in self.tasks.iter().enumerate() {
            if task.name == name {
                return Some(index);
            }
        }
        None
    }

    /// Gives a task by name.
    pub fn task(&self, name: &str) -> Option<&Task> {
        let index = self.task_index(name);
        let Some(index) = index else {
            return None;
        };
        self.tasks.get(index)
    }

    /// The size in bytes of the region of the status block of the system monitor: one page of 4096
    /// bytes for each 64 tasks of the task capacity, because the block holds a record of each task
    /// (SPH-DBG-061, SPH-KRN-087).
    pub const MONITOR_STATUS_BYTES: u32 = if hs_sophron_task::TASK_CAPACITY > 64 {
        2 * MONITOR_PAGE_BYTES
    } else {
        MONITOR_PAGE_BYTES
    };

    /// Gives the size in bytes of a cell or ring object, as the cell library lays it out.
    pub fn cell_bytes(cell: &Cell) -> u32 {
        let words = cell.words;
        let Some(slots) = cell.slots else {
            return words.saturating_add(1).saturating_mul(4);
        };
        let slot_bytes = words.saturating_add(1).saturating_mul(4);
        slots.saturating_mul(slot_bytes).saturating_add(4)
    }
}

/// Gives the names of the boards of a catalogue.
fn board_names(catalogue: &Catalogue) -> Vec<String> {
    let mut names = Vec::new();
    for (name, _) in &catalogue.boards {
        names.push(name.clone());
    }
    names
}

/// Gives the nearest parent directory of `path` that holds a `boards` directory, joined with
/// `boards`.
fn boards_root(path: &Path) -> Option<std::path::PathBuf> {
    let absolute = std::fs::canonicalize(path);
    let Ok(absolute) = absolute else {
        return None;
    };
    let mut directory = absolute.parent();
    // HA-ALLOW(HA-BOUNDED-LOOP): each iteration moves one directory up; the root has no parent.
    while let Some(current) = directory {
        let candidate = current.join("boards");
        if candidate.is_dir() {
            return Some(candidate);
        }
        directory = current.parent();
    }
    None
}

/// The interrupt of each line of a shared controller shall be an interrupt of the manifest, with the
/// owner and the bit of the line (SPH-BLD-021).
fn check_line_irqs(irqs: &[Irq], lines: &[crate::devices::SystemLine]) -> Vec<String> {
    let mut errors = Vec::new();
    for line in lines {
        let mut found = false;
        for irq in irqs {
            let same = irq.irq == line.line.irq && irq.owner == line.owner && irq.bit == line.bit;
            found = found || same;
        }
        if !found {
            errors.push(format!(
                "interrupt line `{}` needs interrupt {} with owner `{}` and bit {} in the manifest",
                line.line.name, line.line.irq, line.owner, line.bit
            ));
        }
    }
    errors
}

/// Gives the base and the size of each peripheral from the boards. A peripheral shall be on each
/// board, at the same base and with the same size, so that the region plan does not depend on the
/// board (SPH-PORT-023).
fn resolve_peripherals(
    raw: &[RawPeripheral],
    catalogue: &Catalogue,
) -> (Vec<Peripheral>, Vec<ManifestError>) {
    let mut peripherals = Vec::new();
    let mut errors = Vec::new();
    for peripheral in raw {
        let resolved = resolve_peripheral(peripheral, catalogue);
        let Ok(resolved) = resolved else {
            errors.push(ManifestError::Rule(resolved.err().unwrap_or_default()));
            continue;
        };
        peripherals.push(resolved);
    }
    (peripherals, errors)
}

fn resolve_peripheral(raw: &RawPeripheral, catalogue: &Catalogue) -> Result<Peripheral, String> {
    if is_task_area(&raw.name, catalogue) {
        return resolve_task_area(raw, catalogue);
    }
    let place = place_of(&raw.name, catalogue);
    let Ok((base, size, vbus_detect, bus_master)) = place else {
        return Err(place.err().unwrap_or_default());
    };
    let pins = pins_of(&raw.name, catalogue);
    let Ok(pins) = pins else {
        return Err(pins.err().unwrap_or_default());
    };
    let card_detect = card_detect_of(&raw.name, catalogue);
    let Ok(card_detect) = card_detect else {
        return Err(card_detect.err().unwrap_or_default());
    };
    let link = link_of(&raw.name, catalogue);
    let Ok(link) = link else {
        return Err(link.err().unwrap_or_default());
    };
    let read_only = read_only_of(&raw.name, catalogue);
    let Ok(read_only) = read_only else {
        return Err(read_only.err().unwrap_or_default());
    };
    Ok(Peripheral {
        name: raw.name.clone(),
        base,
        size,
        owner: raw.owner.clone(),
        bus_master,
        vbus_detect,
        card_detect,
        poll_us: raw.poll_us,
        irq: board_irq(&raw.name, catalogue),
        pins,
        rings_core: rings_core_of(&raw.name, catalogue),
        link,
        read_only,
        task_area: false,
        safety_area: false,
    })
}

/// Tells whether a board of the catalogue declares `name` as a task memory area (SPH-PORT-111).
fn is_task_area(name: &str, catalogue: &Catalogue) -> bool {
    let mut found = false;
    for (_, board) in &catalogue.boards {
        found = found || board.task_area(name).is_some();
    }
    found
}

/// @relation(SPH-BLD-062, SPH-PORT-111, scope=function)
/// Gives the task memory area `name` as a peripheral of its owner: one device region, with no
/// clock, no reset and no pin. Each board of the catalogue states it at one base and size, with one
/// set of kinds, because one manifest builds one region plan for all its boards (SPH-PORT-111,
/// SPH-BLD-062).
fn resolve_task_area(raw: &RawPeripheral, catalogue: &Catalogue) -> Result<Peripheral, String> {
    let name = &raw.name;
    let mut found: Option<crate::board::TaskArea> = None;
    for (board_name, board) in &catalogue.boards {
        let Some(area) = board.task_area(name) else {
            return Err(format!(
                "task memory area `{name}` is not an area of board `{board_name}`"
            ));
        };
        let Some(first) = &found else {
            found = Some(area.clone());
            continue;
        };
        let same = first.area() == area.area()
            && first.is_safety() == area.is_safety()
            && first.is_read_only() == area.is_read_only();
        if !same {
            return Err(format!(
                "task memory area `{name}` differs on board `{board_name}`"
            ));
        }
    }
    let Some(area) = found else {
        return Err(format!("task memory area `{name}` has no board"));
    };
    Ok(Peripheral {
        name: name.clone(),
        base: area.base,
        size: area.size,
        owner: raw.owner.clone(),
        bus_master: None,
        vbus_detect: None,
        card_detect: None,
        poll_us: raw.poll_us,
        irq: None,
        pins: Vec::new(),
        rings_core: None,
        link: None,
        read_only: area.is_read_only(),
        task_area: true,
        safety_area: area.is_safety(),
    })
}

/// The place of a peripheral on the boards: its base, its size, its VBUS sensing and the kind of its
/// bus master.
type Place = (u32, u32, Option<bool>, Option<String>);

/// Gives the place of peripheral `name`, on which each board of the catalogue agrees, because one
/// manifest builds one set of task peripherals for all its boards.
fn place_of(name: &str, catalogue: &Catalogue) -> Result<Place, String> {
    let mut found: Option<(u32, u32, Option<bool>)> = None;
    let mut bus_master = None;
    for (board_name, board) in &catalogue.boards {
        let Some(instance) = board.peripheral(name) else {
            return Err(format!(
                "peripheral `{name}` is not a peripheral of board `{board_name}`"
            ));
        };
        let place = (instance.base, instance.size, instance.vbus_sensing());
        bus_master.clone_from(&instance.bus_master);
        let Some(first) = found else {
            found = Some(place);
            continue;
        };
        if (first.0, first.1) != (place.0, place.1) {
            return Err(format!(
                "peripheral `{name}` is at another base or size on board `{board_name}`"
            ));
        }
        if first.2 != place.2 {
            return Err(format!(
                "peripheral `{name}` has another `vbus_detect` on board `{board_name}`"
            ));
        }
    }
    let Some((base, size, vbus_detect)) = found else {
        return Err(format!("peripheral `{name}` has no board"));
    };
    Ok((base, size, vbus_detect, bus_master))
}

/// Tells whether the boards of the catalogue declare peripheral `name` read-only. The boards agree on
/// it, because one manifest builds one region plan for all its boards (SPH-BLD-059).
fn read_only_of(name: &str, catalogue: &Catalogue) -> Result<bool, String> {
    let mut found: Option<bool> = None;
    for (board_name, board) in &catalogue.boards {
        let Some(instance) = board.peripheral(name) else {
            continue;
        };
        let read_only = instance.is_read_only();
        let Some(first) = found else {
            found = Some(read_only);
            continue;
        };
        if first != read_only {
            return Err(format!(
                "peripheral `{name}` has another `read_only` on board `{board_name}`"
            ));
        }
    }
    Ok(found.unwrap_or(false))
}

/// Gives the link of peripheral `name` on the boards of the catalogue, which agree on it, because one
/// manifest builds one set of task peripherals for all its boards (SPH-BLD-045).
fn link_of(name: &str, catalogue: &Catalogue) -> Result<Option<crate::board::Link>, String> {
    let mut found: Option<Option<crate::board::Link>> = None;
    for (board_name, board) in &catalogue.boards {
        let Some(instance) = board.peripheral(name) else {
            continue;
        };
        let link = instance.link();
        let Some(first) = found else {
            found = Some(link);
            continue;
        };
        if first != link {
            return Err(format!(
                "peripheral `{name}` has another link on board `{board_name}`"
            ));
        }
    }
    Ok(found.flatten())
}

/// Gives the pins that the boards state for the peripheral `name`. Each board shall state the same
/// pins, because one manifest builds one set of task peripherals for all its boards (SPH-BLD-037).
fn pins_of(name: &str, catalogue: &Catalogue) -> Result<Vec<crate::board::PeripheralPin>, String> {
    let mut found: Option<Vec<crate::board::PeripheralPin>> = None;
    for (board_name, board) in &catalogue.boards {
        let pins: Vec<crate::board::PeripheralPin> =
            board.pins_of(name).into_iter().cloned().collect();
        let Some(first) = &found else {
            found = Some(pins);
            continue;
        };
        if *first != pins {
            return Err(format!(
                "peripheral `{name}` has other pins on board `{board_name}`"
            ));
        }
    }
    Ok(found.unwrap_or_default())
}

/// Gives the doorbell interrupt that the first board declares (SPH-MC-011).
fn doorbell_irq_of(catalogue: &Catalogue) -> Option<u8> {
    let Some((_, board)) = catalogue.boards.first() else {
        return None;
    };
    board.doorbell_irq
}

/// Gives the sources of the divided interrupt lines that the first board declares (SPH-PORT-066).
fn interrupt_sources_of(catalogue: &Catalogue) -> Vec<crate::board::InterruptSource> {
    let Some((_, board)) = catalogue.boards.first() else {
        return Vec::new();
    };
    board.interrupt_sources.clone()
}

/// Gives the SHA-256 of the manifest text (SPH-BLD-009).
fn sha256_of(text: &str) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(text.as_bytes()).into()
}

/// Gives the core that the doorbell `name` interrupts, as the first board declares it.
fn rings_core_of(name: &str, catalogue: &Catalogue) -> Option<u8> {
    for (_, board) in &catalogue.boards {
        if let Some(instance) = board.peripheral(name) {
            return instance.rings_core;
        }
    }
    None
}

/// Gives the interrupt that the first board declares for peripheral `name`.
fn board_irq(name: &str, catalogue: &Catalogue) -> Option<u8> {
    for (_, board) in &catalogue.boards {
        if let Some(instance) = board.peripheral(name) {
            return instance.irq;
        }
    }
    None
}

/// Gives the card detect switch of peripheral `name` on the boards of the catalogue, which agree on
/// it (SPH-BLD-025).
fn card_detect_of(name: &str, catalogue: &Catalogue) -> Result<Option<CardDetect>, String> {
    let mut found: Option<Option<CardDetect>> = None;
    for (board_name, board) in &catalogue.boards {
        let Some(instance) = board.peripheral(name) else {
            continue;
        };
        let detect = detect_on_board(name, instance, board);
        let Ok(detect) = detect else {
            return Err(detect.err().unwrap_or_default());
        };
        let Some(first) = &found else {
            found = Some(detect);
            continue;
        };
        if *first != detect {
            return Err(format!(
                "peripheral `{name}` has another card detect switch on board `{board_name}`"
            ));
        }
    }
    Ok(found.flatten())
}

/// Gives the card detect switch of a peripheral on one board.
fn detect_on_board(
    name: &str,
    instance: &crate::board::BoardPeripheral,
    board: &crate::board::Board,
) -> Result<Option<CardDetect>, String> {
    let (Some(port), Some(pin)) = (&instance.card_detect_port, instance.card_detect_pin) else {
        return Ok(None);
    };
    let is_gpio = port.starts_with("gpio");
    let Some(declared) = board.peripheral(port) else {
        return Err(format!(
            "the card detect port `{port}` of `{name}` is not a GPIO port of the board"
        ));
    };
    if !is_gpio {
        return Err(format!(
            "the card detect port `{port}` of `{name}` is not a GPIO port of the board"
        ));
    }
    Ok(Some(CardDetect {
        port: port.clone(),
        base: declared.base,
        size: declared.size,
        pin,
    }))
}

/// Turns the parser result into the value or the parser message.
fn match_raw<T>(parsed: Result<T, toml::de::Error>) -> Result<T, String> {
    let Ok(raw) = parsed else {
        return Err(describe_failure(parsed));
    };
    Ok(raw)
}

/// Gives the parser message of a failed parse.
fn describe_failure<T>(parsed: Result<T, toml::de::Error>) -> String {
    let Err(error) = parsed else {
        return String::new();
    };
    error.to_string()
}
