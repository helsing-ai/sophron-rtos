// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A model of a target for the shim core tests: an address space, a memory protection unit, saved
//! task contexts, an interrupt controller and a chip time base (SPH-SHIM-002).

#![allow(dead_code, reason = "each test file uses part of the model")]

use hs_sophron_shim_core::{
    AnnexTable, Arch, Area, Chip, CoreState, Mechanism, SelfTestStep, Stack, StepKind,
};
use hs_sophron_table::{
    Band, IrqEntry, KernelImage, REGION_EXECUTE, REGION_READ, REGION_WRITE, RegionEntry,
    TableHeader, TaskEntry, TaskImage, encode, seal,
};
use hs_sophron_task::{
    CallWords, DeviceId, ReturnWords, Span, Start, Syscall, TaskIndex, encode_call,
};
use std::cell::RefCell;
use std::collections::BTreeMap;

thread_local! {
    /// The actions of the model architecture layer and of the model chip that a test of an order
    /// across both reads: the interrupt enables, the selection of a task, the alarm and the safe
    /// state. Each test runs in its own thread.
    static ORDER: RefCell<Vec<Action>> = const { RefCell::new(Vec::new()) };
}

/// Records an action in the order across the model architecture layer and the model chip.
fn record_order(action: &Action) {
    ORDER.with_borrow_mut(|order| order.push(action.clone()));
}

/// Gives the actions of the order across the model architecture layer and the model chip since the
/// last call, and clears them.
pub fn take_order() -> Vec<Action> {
    ORDER.with_borrow_mut(std::mem::take)
}

/// Gives a state of the shim core for one boot, as a kernel image gives its static state
/// (SPH-SHIM-082). A test leaks it, so that the shim core that a helper gives outlives the helper.
pub fn make_state<'table>() -> &'table mut CoreState<'table> {
    Box::leak(Box::new(CoreState::INITIAL))
}

/// The base address of the model memory.
pub const MEMORY_BASE: u32 = 0x2000_0000;
/// The size of the model memory.
pub const MEMORY_SIZE: u32 = 0x1_0000;
/// The base address of the model task code area.
pub const CODE_BASE: u32 = 0x0800_0000;
/// The size of the model task code area.
pub const CODE_SIZE: u32 = 0x10_0000;

/// The task memory areas of the model core: the code area and the model memory (SPH-SHIM-072).
pub const MODEL_TASK_AREAS: [Area; 2] = [
    Area {
        base: CODE_BASE,
        size: CODE_SIZE,
    },
    Area {
        base: MEMORY_BASE,
        size: MEMORY_SIZE,
    },
];

/// The peripheral areas that the model chip permits a task to own (SPH-SHIM-072).
pub const MODEL_PERIPHERAL_AREAS: [Area; 2] = [
    Area {
        base: 0x4000_0000,
        size: 0x1000,
    },
    Area {
        base: 0x4000_4000,
        size: 0x1000,
    },
];

/// The area that the model chip permits a safety task only to own (SPH-PORT-105).
pub const MODEL_SAFETY_AREAS: [Area; 1] = [Area {
    base: 0x4001_0000,
    size: 0x400,
}];

/// The area that the model chip permits a task to read and not to write (SPH-PORT-107).
pub const MODEL_READ_ONLY_AREAS: [Area; 1] = [Area {
    base: 0x1FFF_7500,
    size: 0x100,
}];

/// The size of the data region of each task.
pub const DATA_SIZE: u32 = 0x1000;

/// The data region of a task: each task owns one 4 KiB block.
pub fn data_base(task: u8) -> u32 {
    MEMORY_BASE + u32::from(task) * DATA_SIZE
}

/// Everything that the shim core did to the model, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Regions(Vec<RegionEntry>),
    Result(u8, ReturnWords),
    Reset {
        task: u8,
        entry: u32,
        stack_base: u32,
        stack_top: u32,
        start: Start,
    },
    Zero {
        base: u32,
        size: u32,
    },
    Select(Option<u8>),
    Irq(u8, bool),
    ClearPending(u8),
    Copy {
        from: u32,
        to: u32,
        len: u16,
    },
    Alarm(Option<u64>),
    SafeState,
    Acknowledge(u8),
    ReadSources(u8),
    ResetPeripherals(u8),
    Prepare(Vec<RegionEntry>),
    ReadDeviceId,
    ReadBack(Vec<RegionEntry>),
    ArchStep(u8, Vec<RegionEntry>),
    ChipStep(u8),
    ChipCrc {
        start: u32,
        length: u32,
    },
    FaultReport(u8),
    /// The shim core asked for the report of the non-maskable interrupt (SPH-PORT-108).
    NmiReport,
    Read {
        address: u32,
        len: usize,
    },
}

/// The interrupt of the alarm of the model chip.
pub const MODEL_ALARM_IRQ: u8 = 31;
/// The fault interrupts of the model chip (SPH-SHIM-063): the report of an uncorrectable memory error,
/// and the report of a fault collection unit.
pub const MODEL_FAULT_IRQS: [u8; 2] = [40, 41];

/// The start address of the kernel image of a test system.
pub const KERNEL_START: u32 = 0x0010_0000;
/// The length of the kernel image of a test system.
pub const KERNEL_LENGTH: u32 = 0x200;
/// The largest length of the image of a task of a test system.
pub const TASK_IMAGE_LENGTH: u32 = 0x100;

/// The byte of the model flash at `address`, when no test changed it: a function of the address,
/// so that [`table_of`] gives the CRC of each image without the model.
pub fn flash_byte(address: u32) -> u8 {
    let [a, b, c, d] = address.to_le_bytes();
    a ^ b.rotate_left(3) ^ c.rotate_left(5) ^ d ^ 0x5A
}

/// The CRC-32C of the `length` bytes of the model flash from `start`.
pub fn flash_crc(start: u32, length: u32) -> u32 {
    let bytes: Vec<u8> = (start..start + length).map(flash_byte).collect();
    hs_sophron_table::crc32c(&bytes)
}

/// The model architecture.
pub struct ModelArch {
    pub slots: u8,
    /// The MPU flags of an image table that the model accepts.
    pub accepted_rules: u8,
    pub memory: Vec<u8>,
    /// Each byte of the flash that a test changed; every other byte is [`flash_byte`].
    pub flash: BTreeMap<u32, u8>,
    pub calls: BTreeMap<u8, CallWords>,
    pub actions: Vec<Action>,
    /// The region registers of the model memory protection unit: one slot for each region, `None`
    /// for a disabled slot.
    pub mpu: Vec<Option<RegionEntry>>,
    /// A slot whose register does not take a written value, as a stuck register would: a test
    /// sets it to inject a fault of the memory protection unit (SPH-SHIM-059).
    pub stuck_slot: Option<usize>,
    /// The result of each step of the architecture layer; a step that is not here passes.
    pub arch_step_results: BTreeMap<u8, bool>,
}

/// The part size of the image CRC step of the model chip.
pub const MODEL_PART_BYTES: u32 = 128;

/// The steps of the model architecture layer: the read-back of the memory protection unit, which
/// the shim core runs (SPH-SHIM-061), then one step of the layer, which reads the regions of the
/// caller.
pub const MODEL_ARCH_STEPS: [SelfTestStep; 2] = [
    SelfTestStep {
        kind: StepKind::MpuReadBack,
        part: "model memory protection unit",
        technique: "read-back of the region registers",
        table: AnnexTable::A8,
        bound_us: 5,
    },
    SelfTestStep {
        kind: StepKind::Arch(0),
        part: "model processor registers",
        technique: "walking bit",
        table: AnnexTable::A4,
        bound_us: 5,
    },
];

/// The steps of the model chip layer: the image CRC step, then one step of the chip.
pub const MODEL_CHIP_STEPS: [SelfTestStep; 2] = [
    SelfTestStep {
        kind: StepKind::ImageCrc {
            part_bytes: MODEL_PART_BYTES,
        },
        part: "model flash",
        technique: "CRC-32C (IEC 61508-7 A.4.4)",
        table: AnnexTable::A5,
        bound_us: 10,
    },
    SelfTestStep {
        kind: StepKind::Chip(0),
        part: "model RAM ECC",
        technique: "corrected error count",
        table: AnnexTable::A6,
        bound_us: 5,
    },
];

impl ModelArch {
    pub fn new(slots: u8) -> ModelArch {
        ModelArch {
            slots,
            accepted_rules: hs_sophron_table::MPU_BACKGROUND_DISABLED,
            memory: vec![0; MEMORY_SIZE as usize],
            flash: BTreeMap::new(),
            calls: BTreeMap::new(),
            actions: Vec::new(),
            mpu: vec![None; usize::from(slots)],
            stuck_slot: None,
            arch_step_results: BTreeMap::new(),
        }
    }

    pub fn write(&mut self, addr: u32, bytes: &[u8]) {
        let start = (addr - MEMORY_BASE) as usize;
        self.memory[start..start + bytes.len()].copy_from_slice(bytes);
    }

    pub fn read(&self, addr: u32, len: usize) -> &[u8] {
        let start = (addr - MEMORY_BASE) as usize;
        &self.memory[start..start + len]
    }
}

impl Arch for ModelArch {
    fn region_slots(&self) -> u8 {
        self.slots
    }

    fn accepts_region_rules(&self, mpu_flags: u8) -> bool {
        mpu_flags == self.accepted_rules
    }

    fn can_program(&self, region: &RegionEntry) -> bool {
        region.size.is_power_of_two()
            && region.size >= 32
            && region.base.is_multiple_of(region.size)
    }

    fn program_regions(&mut self, regions: &[RegionEntry]) {
        for (slot, register) in self.mpu.iter_mut().enumerate() {
            if self.stuck_slot == Some(slot) {
                continue;
            }
            *register = regions.get(slot).copied();
        }
        self.actions.push(Action::Regions(regions.to_vec()));
    }

    fn read_back_regions(&mut self, regions: &[RegionEntry]) -> bool {
        self.actions.push(Action::ReadBack(regions.to_vec()));
        regions.len() <= self.mpu.len()
            && self
                .mpu
                .iter()
                .enumerate()
                .all(|(slot, register)| *register == regions.get(slot).copied())
    }

    fn call_words(&self, task: TaskIndex) -> CallWords {
        self.calls.get(&task.0).copied().unwrap_or([u32::MAX; 8])
    }

    fn write_result(&mut self, task: TaskIndex, words: &ReturnWords) {
        self.actions.push(Action::Result(task.0, *words));
    }

    fn frame_bytes(&self) -> u32 {
        FRAME_BYTES
    }

    fn reset_context(&mut self, task: TaskIndex, entry: u32, stack: Stack, start: Start) {
        self.actions.push(Action::Reset {
            task: task.0,
            entry,
            stack_base: stack.base,
            stack_top: stack.top,
            start,
        });
    }

    fn select(&mut self, task: Option<TaskIndex>) {
        let action = Action::Select(task.map(|task| task.0));
        record_order(&action);
        self.actions.push(action);
    }

    fn set_irq(&mut self, irq: u8, enabled: bool) {
        let action = Action::Irq(irq, enabled);
        record_order(&action);
        self.actions.push(action);
    }

    fn clear_pending(&mut self, irq: u8) {
        self.actions.push(Action::ClearPending(irq));
    }

    fn copy(&mut self, from: u32, to: u32, len: u16) {
        let bytes = self.read(from, usize::from(len)).to_vec();
        self.write(to, &bytes);
        self.actions.push(Action::Copy { from, to, len });
    }

    fn zero(&mut self, base: u32, size: u32) {
        let in_memory = base >= MEMORY_BASE && base + size <= MEMORY_BASE + MEMORY_SIZE;
        if in_memory {
            self.write(base, &vec![0; size as usize]);
        }
        self.actions.push(Action::Zero { base, size });
    }

    const SELF_TEST_STEPS: &'static [SelfTestStep] = &MODEL_ARCH_STEPS;

    fn run_arch_step(&mut self, step: u8, regions: &[RegionEntry]) -> bool {
        self.actions.push(Action::ArchStep(step, regions.to_vec()));
        self.arch_step_results.get(&step).copied().unwrap_or(true)
    }

    fn read_bytes(&mut self, address: u32, bytes: &mut [u8]) {
        self.actions.push(Action::Read {
            address,
            len: bytes.len(),
        });
        for (offset, slot) in bytes.iter_mut().enumerate() {
            let at = address + offset as u32;
            *slot = self.flash.get(&at).copied().unwrap_or(flash_byte(at));
        }
    }
}

/// The model chip. The tests move its time.
pub struct ModelChip {
    pub now_us: u64,
    pub alarm: Option<u64>,
    pub safe: bool,
    pub actions: Vec<Action>,
    pub core: u8,
    /// The pending bits of the divided line [`DIVIDED_LINE`], which a test sets before a trap.
    pub pending: u32,
    /// The device ID that the model chip gives.
    pub device_id: Option<DeviceId>,
    /// The result of each step of the chip layer; a step that is not here passes.
    pub chip_step_results: BTreeMap<u8, bool>,
    /// The microseconds that each read of the time adds, so that a test makes a step slow.
    pub tick_us: u64,
    /// The secret regions that the shim core gave to the safe state.
    pub secrets: Vec<RegionEntry>,
    /// The CRC unit of the model chip, or `None` for a chip with no CRC unit (SPH-PORT-101). The
    /// unit reads the model flash with these changed bytes, and adds `crc_offset` to each result,
    /// so that a test gives a unit that computes a wrong value.
    pub crc_unit: Option<BTreeMap<u32, u8>>,
    /// The value that the CRC unit adds to each CRC; zero for a unit that computes CRC-32C.
    pub crc_offset: u32,
    /// The report of each fault interrupt: true for an uncorrectable fault. A fault interrupt that
    /// is not here is uncorrectable.
    pub fault_reports: BTreeMap<u8, bool>,
    /// The number of corrected errors that the model chip counted.
    pub corrected: u32,
    /// The address of the double flash error that the report of the non-maskable interrupt gives,
    /// or `None` for a report with no address (SPH-PORT-108).
    pub nmi_address: Option<u32>,
}

/// The line that the model chip divides into sources: source number `SOURCE_BASE + n` is bit `n`.
pub const DIVIDED_LINE: u8 = 28;
/// The source number of bit 0 of the divided line.
pub const SOURCE_BASE: u8 = 64;

impl ModelChip {
    pub fn new() -> ModelChip {
        ModelChip {
            now_us: 0,
            alarm: None,
            safe: false,
            actions: Vec::new(),
            core: 0,
            pending: 0,
            device_id: None,
            chip_step_results: BTreeMap::new(),
            tick_us: 0,
            secrets: Vec::new(),
            crc_unit: None,
            crc_offset: 0,
            fault_reports: BTreeMap::new(),
            corrected: 0,
            nmi_address: None,
        }
    }

    /// A model chip with a CRC unit that reads the model flash with the changed bytes `flash`.
    pub fn with_crc_unit(flash: BTreeMap<u32, u8>) -> ModelChip {
        ModelChip {
            crc_unit: Some(flash),
            ..ModelChip::new()
        }
    }
}

impl Chip for ModelChip {
    const SELF_TEST_STEPS: &'static [SelfTestStep] = &MODEL_CHIP_STEPS;
    const SAFETY_MECHANISMS: &'static [Mechanism] = &[];
    const FAULT_IRQS: &'static [u8] = &MODEL_FAULT_IRQS;
    const TASK_PERIPHERAL_AREAS: &'static [Area] = &MODEL_PERIPHERAL_AREAS;
    const SAFETY_TASK_AREAS: &'static [Area] = &MODEL_SAFETY_AREAS;
    const READ_ONLY_AREAS: &'static [Area] = &MODEL_READ_ONLY_AREAS;

    fn nmi_report(&mut self) -> Option<u32> {
        self.actions.push(Action::NmiReport);
        self.nmi_address
    }

    fn fault_report(&mut self, irq: u8) -> bool {
        self.actions.push(Action::FaultReport(irq));
        let uncorrectable = self.fault_reports.get(&irq).copied().unwrap_or(true);
        if !uncorrectable {
            self.corrected += 1;
        }
        uncorrectable
    }

    fn run_chip_step(&mut self, step: u8) -> bool {
        self.actions.push(Action::ChipStep(step));
        self.chip_step_results.get(&step).copied().unwrap_or(true)
    }

    fn alarm_irq(&self) -> u8 {
        MODEL_ALARM_IRQ
    }

    fn prepare_peripherals(&mut self, regions: &[RegionEntry]) {
        self.actions.push(Action::Prepare(regions.to_vec()));
    }

    fn core(&self) -> u8 {
        self.core
    }

    fn now_us(&mut self) -> u64 {
        self.now_us += self.tick_us;
        self.now_us
    }

    fn device_id(&mut self) -> Option<DeviceId> {
        self.actions.push(Action::ReadDeviceId);
        self.device_id
    }

    fn set_alarm(&mut self, at_us: Option<u64>) {
        self.alarm = at_us;
        let action = Action::Alarm(at_us);
        record_order(&action);
        self.actions.push(action);
    }

    fn enter_safe_state(&mut self, secrets: &[RegionEntry]) {
        self.safe = true;
        self.secrets = secrets.to_vec();
        record_order(&Action::SafeState);
        self.actions.push(Action::SafeState);
    }

    fn acknowledge(&mut self, irq: u8) {
        self.actions.push(Action::Acknowledge(irq));
    }

    fn reset_peripherals(&mut self, task: TaskIndex) {
        self.actions.push(Action::ResetPeripherals(task.0));
    }

    fn pending_sources(&mut self, line: u8) -> Option<u32> {
        if line != DIVIDED_LINE {
            return None;
        }
        self.actions.push(Action::ReadSources(line));
        Some(std::mem::take(&mut self.pending))
    }

    fn source_of(&self, irq: u8) -> Option<(u8, u8)> {
        let bit = irq.checked_sub(SOURCE_BASE)?;
        (bit < 8).then_some((DIVIDED_LINE, bit))
    }

    fn crc32c_of(&mut self, start: u32, length: u32) -> Option<u32> {
        let flash = self.crc_unit.as_ref()?;
        self.actions.push(Action::ChipCrc { start, length });
        let bytes: Vec<u8> = (start..start + length)
            .map(|at| flash.get(&at).copied().unwrap_or(flash_byte(at)))
            .collect();
        Some(hs_sophron_table::crc32c(&bytes).wrapping_add(self.crc_offset))
    }
}

/// One task of a test system.
#[derive(Clone, Copy)]
pub struct Spec {
    pub band: Band,
    pub send_mask: hs_sophron_task::TaskMask,
    pub post_mask: hs_sophron_task::TaskMask,
    pub grants: u8,
}

pub const fn safety() -> Spec {
    Spec {
        band: Band::Safety,
        send_mask: 0,
        post_mask: 0,
        grants: 0,
    }
}

pub const fn qm() -> Spec {
    Spec {
        band: Band::Qm,
        send_mask: 0,
        post_mask: 0,
        grants: 0,
    }
}

impl Spec {
    pub const fn sends(mut self, mask: hs_sophron_task::TaskMask) -> Spec {
        self.send_mask = mask;
        self
    }

    pub const fn grants(mut self, grants: u8) -> Spec {
        self.grants = grants;
        self
    }
}

/// The code region of a task.
pub fn code_base(task: u8) -> u32 {
    CODE_BASE + u32::from(task) * 0x1000
}

/// The size of the first context that the model writes below the top of a stack.
pub const FRAME_BYTES: u32 = 32;

/// The stack size of each task.
pub const STACK_BYTES: u32 = 1024;

/// The regions of a task: one code region and one data region of its own.
pub fn regions_of(task: u8) -> [RegionEntry; 2] {
    [
        RegionEntry {
            base: code_base(task),
            size: 0x1000,
            attributes: REGION_READ | REGION_EXECUTE,
        },
        RegionEntry {
            base: data_base(task),
            size: DATA_SIZE,
            attributes: REGION_READ | REGION_WRITE,
        },
    ]
}

/// Encodes a table: task 0 is the supervisor; each task has the two regions of [`regions_of`].
pub fn table(specs: &[Spec], irqs: &[(u8, u8, u32)]) -> Vec<u8> {
    let tasks: Vec<(Spec, Vec<RegionEntry>, u32)> = specs
        .iter()
        .enumerate()
        .map(|(index, spec)| {
            let regions = regions_of(u8::try_from(index).unwrap()).to_vec();
            (*spec, regions, STACK_BYTES)
        })
        .collect();
    table_of(&tasks, irqs)
}

/// Encodes and seals a table from the spec, the region records and the stack size of each task.
pub fn table_of(tasks: &[(Spec, Vec<RegionEntry>, u32)], irqs: &[(u8, u8, u32)]) -> Vec<u8> {
    table_of_core(tasks, irqs, 0)
}

/// Encodes and seals the table part of core `core`.
pub fn table_of_core(
    tasks: &[(Spec, Vec<RegionEntry>, u32)],
    irqs: &[(u8, u8, u32)],
    core: u8,
) -> Vec<u8> {
    let mut regions = Vec::new();
    let entries: Vec<TaskEntry> = tasks
        .iter()
        .enumerate()
        .map(|(index, (spec, task_regions, stack_bytes))| {
            let index = u8::try_from(index).unwrap();
            let first_region = u8::try_from(regions.len()).unwrap();
            regions.extend_from_slice(task_regions);
            TaskEntry {
                name: [0; 16],
                band: spec.band,
                priority: index,
                first_region,
                region_count: u8::try_from(task_regions.len()).unwrap(),
                restart_times: 3,
                restart_window_s: 0,
                budget_us: 10_000,
                stack_bytes: *stack_bytes,
                send_mask: spec.send_mask,
                post_mask: spec.post_mask,
                period_us: 1_000_000,
                period_budget_us: 1_000_000,
                grants: spec.grants,
            }
        })
        .collect();
    let irqs: Vec<IrqEntry> = irqs
        .iter()
        .map(|&(irq, owner, bits)| IrqEntry { irq, owner, bits })
        .collect();
    let header = TableHeader {
        task_count: 0,
        irq_count: 0,
        region_count: 0,
        region_limit: 8,
        mpu_flags: 1,
        supervisor: 0,
        fault_bits: 1 << 31,
        debug_image: false,
        core,
        task_capacity: hs_sophron_task::TASK_CAPACITY,
        interrupt_capacity: hs_sophron_task::INTERRUPT_CAPACITY,
    };
    let mut buffer = vec![0u8; 4096];
    let len = encode(&header, &entries, &irqs, &regions, &mut buffer).expect("test table encodes");
    buffer.truncate(len);
    seal_for_model_flash(&mut buffer, tasks);
    buffer
}

/// Writes the image CRCs of the model flash into a test table: the kernel image at
/// [`KERNEL_START`], and the first [`TASK_IMAGE_LENGTH`] bytes of the code region of each task.
fn seal_for_model_flash(table: &mut [u8], tasks: &[(Spec, Vec<RegionEntry>, u32)]) {
    let images: Vec<TaskImage> = tasks
        .iter()
        .map(|(_, task_regions, _)| {
            let Some(code) = task_regions.first() else {
                return TaskImage { length: 0, crc: 0 };
            };
            let length = code.size.min(TASK_IMAGE_LENGTH);
            TaskImage {
                length,
                crc: flash_crc(code.base, length),
            }
        })
        .collect();
    let kernel = KernelImage {
        start: KERNEL_START,
        length: KERNEL_LENGTH,
        crc: flash_crc(KERNEL_START, KERNEL_LENGTH),
    };
    seal(table, &kernel, &images).expect("test table seals");
}

/// Places a system call in the saved context of a task.
pub fn set_call(arch: &mut ModelArch, task: u8, call: Syscall, outbox: Span, inbox: Span) {
    arch.calls.insert(task, encode_call(call, outbox, inbox));
}

/// A receive on every notification bit that accepts requests, with a full inbox at the start of
/// the data region of the task.
pub fn recv_all(task: u8) -> (Syscall, Span, Span) {
    (
        Syscall::Recv {
            mask: u32::MAX,
            accept_requests: true,
        },
        Span::EMPTY,
        Span {
            addr: data_base(task),
            len: 128,
        },
    )
}
