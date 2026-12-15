// @relation(SPH-SHIM-003, SPH-SHIM-004, SPH-SHIM-005, SPH-SHIM-006, SPH-SHIM-010, SPH-SHIM-011, SPH-SHIM-012, SPH-SHIM-014, SPH-SHIM-015, SPH-SHIM-020, SPH-SHIM-021, SPH-SHIM-022, SPH-SHIM-023, SPH-SHIM-024, SPH-SHIM-025, SPH-KRN-002, SPH-SHIM-027, SPH-SHIM-028, SPH-SUP-011, SPH-DBG-060, SPH-SHIM-042, SPH-SHIM-043, SPH-SHIM-046, SPH-PORT-063, SPH-SHIM-048, SPH-SHIM-049, SPH-SHIM-050, SPH-SHIM-055, SPH-SHIM-058, SPH-SHIM-060, SPH-PORT-100, SPH-SHIM-059, SPH-STK-054, SPH-PORT-101, SPH-SHIM-063, SPH-SHIM-064, SPH-SHIM-072, SPH-SHIM-082, SPH-SHIM-081, SPH-SHIM-083, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The shim core: events from traps, and the application of each outcome (SPH-KRN-002).

mod selftest;

use crate::check::{
    BootAreas, DeviceAreas, StartPoint, TaskAreas, continues_after_flash_error, in_regions,
    region_permitted, start_point, zeroed_at_boot, zeroed_at_restart,
};
use crate::fault::{faults_are_free, is_fault_irq};
use crate::mechanisms::mechanisms_are_complete;
use crate::secret::{SecretRegions, find_secret_regions};
use crate::sources::{Record, Sources, deliver, held_after_clear, line_enabled, released};
use crate::steps::lists_are_valid;
use crate::target::{Arch, Area, Chip, MAX_REGIONS};
use hs_sophron_kernel::{Event, EventKind, Kernel, Outcome, Transfer};
use hs_sophron_table::{
    Band, CRC32C_INIT, REGION_READ, REGION_WRITE, RegionEntry, Table, crc32c, crc32c_finish,
    crc32c_update,
};
use hs_sophron_task::{
    FaultKind, IrqMask, MAX_INTERRUPTS, MAX_TASKS, Span, Start, Syscall, SyscallReturn, TaskIndex,
    TaskMask, decode_call, encode_return, irq_bit,
};
use selftest::ImageScan;

/// What the processor reported. The architecture layer gives one trap for each entry to the
/// kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trap {
    /// The running task made a system call. Its words are in its saved context.
    Syscall,
    /// The running task faulted. `None`: the architecture layer cannot give the kind.
    TaskFault(Option<FaultKind>),
    /// A fault occurred while the kernel or the shim executed (SPH-SHIM-012).
    PrivilegedFault,
    /// The alarm of the chip layer fired.
    Alarm,
    /// An interrupt occurred.
    Interrupt(u8),
    /// The non-maskable interrupt occurred while a task ran in thread mode (SPH-SHIM-081).
    Nmi,
}

/// The buffers that the current system call of a task gave (SPH-KRN-002).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Buffers {
    outbox: Span,
    inbox: Span,
}

impl Buffers {
    const EMPTY: Buffers = Buffers {
        outbox: Span::EMPTY,
        inbox: Span::EMPTY,
    };
}

/// The state of the shim core of one system: the kernel core and each value that the shim core
/// keeps between two traps. A kernel image holds it in static memory, from [`CoreState::INITIAL`],
/// and the boot fills it in place, so that no copy of it is on the kernel stack (SPH-SHIM-082).
pub struct CoreState<'table> {
    kernel: Kernel,
    table: Option<Table<'table>>,
    buffers: [Buffers; MAX_TASKS],
    running: Option<TaskIndex>,
    alarm_us: Option<u64>,
    masked_irqs: IrqMask,
    /// The interrupt records whose sources are pending and masked (SPH-SHIM-049).
    held_sources: IrqMask,
    halted: bool,
    /// True after the shim core read back the regions that it programmed for the first task
    /// (SPH-SHIM-059).
    regions_read_back: bool,
    /// The index of the next step of the self-test list (SPH-SHIM-060).
    next_step: u8,
    /// The position of the image CRC step in the images (SPH-SHIM-062).
    scan: ImageScan,
    /// The secret regions of the table, which the boot finds after it checked the images; none
    /// before (SPH-PORT-100). The safe state takes them from here, so that it reads no record of
    /// the table before the outputs (SPH-SHIM-025).
    secrets: SecretRegions,
    #[cfg(feature = "monitor")]
    last: Option<(Event, Outcome)>,
}

impl CoreState<'_> {
    /// The state before the boot: the kernel core before its load, and no table.
    pub const INITIAL: CoreState<'static> = CoreState {
        kernel: Kernel::INITIAL,
        table: None,
        buffers: [Buffers::EMPTY; MAX_TASKS],
        running: None,
        alarm_us: None,
        masked_irqs: IrqMask::MAX,
        held_sources: 0,
        halted: false,
        regions_read_back: false,
        next_step: 0,
        scan: ImageScan::START,
        secrets: SecretRegions::NONE,
        #[cfg(feature = "monitor")]
        last: None,
    };
}

/// The shim core of one system: the architecture layer, the chip layer, and the state that the
/// kernel image holds in static memory (SPH-SHIM-082).
pub struct ShimCore<'state, 'table, A: Arch, C: Chip> {
    arch: A,
    chip: C,
    state: &'state mut CoreState<'table>,
}

impl<'state, 'table, A: Arch, C: Chip> ShimCore<'state, 'table, A, C> {
    /// Boots the system from the image table into `state`: it checks the CRC of the table and of
    /// each image (SPH-SHIM-058), the region plan and the start point of
    /// each task (SPH-SHIM-003, SPH-SHIM-006), sets the writable memory to zero (SPH-SHIM-004),
    /// sets each task to its entry point (SPH-SHIM-005), gives the kernel core the boot event and
    /// applies the outcome. The regions of the first task that runs are read back before it runs
    /// (SPH-SHIM-059). These are the start-up tests of the shim core (SPH-STK-054). It refuses a
    /// region of a task outside the task memory areas that the family gives the core, or a device
    /// region outside the peripheral areas of the chip layer and the task memory areas of the board,
    /// and applies the kinds of both; `areas` holds the areas of the family and of the board
    /// (SPH-SHIM-072, SPH-PORT-111). It refuses a chip layer whose list of hardware safety
    /// mechanisms is not complete (SPH-SHIM-083). Every
    /// interrupt is disabled when the function is called. The boot writes each value of `state` in
    /// place, and the shim core that it gives holds only the two layers and the reference to
    /// `state`, so no copy of the state is on the stack (SPH-SHIM-082).
    pub fn boot(
        state: &'state mut CoreState<'table>,
        table: &'table [u8],
        areas: &BootAreas<'_>,
        arch: A,
        chip: C,
    ) -> ShimCore<'state, 'table, A, C> {
        let mut shim = ShimCore { arch, chip, state };
        shim.reset_state();
        shim.state.kernel.load(table);
        let parsed = Table::parse(table);
        let Ok(parsed) = parsed else {
            shim.enter_safe_state();
            return shim;
        };
        shim.state.table = Some(parsed);
        // No record of a corrupt table is used, and no corrupt image runs (SPH-SHIM-058).
        if !shim.images_intact(&parsed) {
            shim.enter_safe_state();
            return shim;
        }
        // A secret attribute on a region that the safe state cannot clear is a defect of the table
        // (SPH-PORT-100). The regions stay in the state for the safe state (SPH-SHIM-025).
        if !find_secret_regions(&parsed, &mut shim.state.secrets) {
            shim.enter_safe_state();
            return shim;
        }
        // A table part of another core would give its tasks the permissions of this core (SPH-MC-006).
        let core_ok = parsed.header().core == shim.chip.core();
        let rules_ok = shim.arch.accepts_region_rules(parsed.header().mpu_flags);
        // A target without a valid self-test list cannot serve the call (SPH-PORT-091), and the
        // integrator takes the diagnostic coverage from the list of mechanisms (SPH-SHIM-083).
        let steps_ok = lists_are_valid(A::SELF_TEST_STEPS, C::SELF_TEST_STEPS);
        let lists_ok = steps_ok && mechanisms_are_complete(C::SAFETY_MECHANISMS);
        // A fault interrupt belongs to the chip layer only (SPH-SHIM-063).
        let faults_ok = shim.faults_free();
        let layers_ok = core_ok && rules_ok && lists_ok && faults_ok;
        // A region over the kernel or over a register block of the chip layer gives a task the
        // protection of each other task (SPH-SHIM-072).
        let areas_ok = regions_permitted::<C>(&parsed, areas);
        let plan_ok =
            layers_ok && areas_ok && shim.regions_fit(&parsed) && shim.start_points_valid();
        if !plan_ok {
            shim.enter_safe_state();
            return shim;
        }
        shim.zero_writable_regions(&parsed);
        // The preparation can lock a bus-level access controller that refuses the read of the ID
        // (SPH-SHIM-050).
        let device_id = shim.chip.device_id();
        shim.prepare_peripherals(&parsed);
        shim.enable_fault_irqs();
        let alarm = shim.chip.alarm_irq();
        shim.arch.set_irq(alarm, true);
        shim.reset_tasks(TaskMask::MAX, Start::Boot);
        if shim.state.halted {
            return shim;
        }
        shim.step(EventKind::Boot { device_id });
        shim
    }

    /// Sets each value of the state but the kernel core to its value in [`CoreState::INITIAL`],
    /// field by field, so that no state is built on the stack. The load of the kernel core sets the
    /// kernel core (SPH-KRN-089).
    fn reset_state(&mut self) {
        let state = &mut *self.state;
        state.table = None;
        state.buffers = [Buffers::EMPTY; MAX_TASKS];
        state.running = None;
        state.alarm_us = None;
        state.masked_irqs = IrqMask::MAX;
        state.held_sources = 0;
        state.halted = false;
        state.regions_read_back = false;
        state.next_step = 0;
        state.scan = ImageScan::START;
        state.secrets = SecretRegions::NONE;
        #[cfg(feature = "monitor")]
        {
            state.last = None;
        }
    }

    /// Tells whether the shim core entered the safe state.
    pub fn halted(&self) -> bool {
        self.state.halted
    }

    /// Gives the task that runs, or `None`.
    pub fn running(&self) -> Option<TaskIndex> {
        self.state.running
    }

    /// Gives the architecture layer, for inspection.
    pub fn arch(&self) -> &A {
        &self.arch
    }

    /// Gives the chip layer, for inspection.
    pub fn chip(&self) -> &C {
        &self.chip
    }

    /// Gives the architecture layer, for a target that keeps its state there.
    pub fn arch_mut(&mut self) -> &mut A {
        &mut self.arch
    }

    /// Gives the chip layer, for a target that keeps its state there.
    pub fn chip_mut(&mut self) -> &mut C {
        &mut self.chip
    }

    /// Handles one trap: it gives the kernel core the event, and applies the outcome. After the
    /// safe state, a trap changes nothing (SPH-SHIM-025).
    pub fn trap(&mut self, trap: Trap) {
        if self.state.halted {
            return;
        }
        if let Trap::Syscall = trap {
            self.syscall();
            return;
        }
        if let Trap::TaskFault(kind) = trap {
            self.task_fault(kind);
            return;
        }
        if let Trap::Alarm = trap {
            self.alarm();
            return;
        }
        if let Trap::Nmi = trap {
            self.nmi();
            return;
        }
        if let Trap::Interrupt(irq) = trap {
            if is_fault_irq(C::FAULT_IRQS, irq) {
                self.fault_interrupt(irq);
                return;
            }
            if let Some(pending) = self.chip.pending_sources(irq) {
                self.sources(irq, pending);
                return;
            }
            // The shared controller holds the edge until it is cleared; its owner cannot reach it
            // (SPH-SHIM-027).
            self.chip.acknowledge(irq);
            self.step(EventKind::Interrupt { irq });
            return;
        }
        self.enter_safe_state();
    }

    /// Tells whether no interrupt record of the image table and not the alarm names a fault
    /// interrupt of the chip layer (SPH-SHIM-063).
    fn faults_free(&self) -> bool {
        let (records, count) = self.records();
        let records = records.get(..count).unwrap_or(&[]);
        faults_are_free(C::FAULT_IRQS, self.chip.alarm_irq(), records)
    }

    /// Clears the pending state of each fault interrupt of the chip layer and enables it
    /// (SPH-SHIM-063). No mask of the kernel core reaches a fault interrupt, because no interrupt
    /// record names one.
    fn enable_fault_irqs(&mut self) {
        for irq in C::FAULT_IRQS {
            self.arch.clear_pending(*irq);
            self.arch.set_irq(*irq, true);
        }
    }

    /// Asks the chip layer for the report of the non-maskable interrupt, and lets the running task
    /// continue only after a double flash error in its own data (SPH-SHIM-081). Each other report
    /// enters the safe state. The kernel core gets no event. It is one function in the executable, so
    /// that its list of image areas is not on the stack of each other trap.
    #[inline(never)]
    fn nmi(&mut self) {
        let address = self.chip.nmi_report();
        let Some(task) = self.state.running else {
            self.enter_safe_state();
            return;
        };
        let (regions, count) = self.regions_of(task);
        let granted = regions.get(..count).unwrap_or(&[]);
        let (images, image_count) = self.image_areas();
        let images = images.get(..image_count).unwrap_or(&[]);
        if !continues_after_flash_error(address, granted, images) {
            self.enter_safe_state();
        }
    }

    /// Gives the area of the kernel image, of each task image and of the image table, and their
    /// number (SPH-SHIM-058, SPH-SHIM-081).
    fn image_areas(&self) -> ([Area; MAX_IMAGE_AREAS], usize) {
        let mut areas = [NO_AREA; MAX_IMAGE_AREAS];
        let mut count: usize = 0;
        let Some(table) = self.state.table else {
            return (areas, 0);
        };
        if let (Some(kernel), Some(slot)) = (table.kernel_image(), areas.get_mut(count)) {
            *slot = Area {
                base: kernel.start,
                size: kernel.length,
            };
            count = count.saturating_add(1);
        }
        if let Some(slot) = areas.get_mut(count) {
            *slot = table_area(&table);
            count = count.saturating_add(1);
        }
        for index in 0..table.header().task_count {
            let Some(image) = table.task_image(index) else {
                continue;
            };
            let (regions, region_count) = self.regions_of(TaskIndex(index));
            let code = regions.get(..region_count).unwrap_or(&[]).first().copied();
            let (Some(code), Some(slot)) = (code, areas.get_mut(count)) else {
                continue;
            };
            *slot = Area {
                base: code.base,
                size: image.length,
            };
            count = count.saturating_add(1);
        }
        (areas, count)
    }

    /// Asks the chip layer for the report of fault interrupt `irq`: an uncorrectable fault enters the
    /// safe state, and a corrected error changes nothing more. The kernel core gets no event
    /// (SPH-SHIM-064).
    fn fault_interrupt(&mut self, irq: u8) {
        if self.chip.fault_report(irq) {
            self.enter_safe_state();
        }
    }

    /// Tells whether the memory protection unit can hold the regions of each task, and can program
    /// each region record (SPH-SHIM-003).
    fn regions_fit(&self, table: &Table<'_>) -> bool {
        let limit = self.arch.region_slots().min(region_capacity());
        for index in 0..table.header().task_count {
            let Some(task) = table.task(index) else {
                return false;
            };
            if task.region_count > limit {
                return false;
            }
        }
        for index in 0..table.header().region_count {
            let Some(region) = table.region(index) else {
                return false;
            };
            if !self.arch.can_program(&region) {
                return false;
            }
        }
        true
    }

    /// Tells whether the image table, the kernel image and the image of each task agree with their
    /// CRC-32C in the image table, and each task image fits its code region (SPH-SHIM-058).
    fn images_intact(&mut self, table: &Table<'_>) -> bool {
        let (Some(crc), Some(kernel)) = (table.crc(), table.kernel_image()) else {
            return false;
        };
        if crc32c(table.crc_covered()) != crc {
            return false;
        }
        if !self.image_matches(kernel.start, kernel.length, kernel.crc) {
            return false;
        }
        for index in 0..table.header().task_count {
            let Some(image) = table.task_image(index) else {
                return false;
            };
            // The first region record of a task is its code region (SPH-SHIM-006).
            let (regions, count) = self.regions_of(TaskIndex(index));
            let Some(code) = regions.get(..count).unwrap_or(&[]).first().copied() else {
                return false;
            };
            if image.length > code.size {
                return false;
            }
            if !self.image_matches(code.base, image.length, image.crc) {
                return false;
            }
        }
        true
    }

    /// Tells whether the `length` bytes from `start` are an image with CRC-32C `crc`. A length of
    /// zero is an image that the build did not seal (SPH-SHIM-058). The CRC unit of the chip computes
    /// the CRC when the chip layer gives one for the range, and the software CRC-32C otherwise
    /// (SPH-PORT-101).
    fn image_matches(&mut self, start: u32, length: u32, crc: u32) -> bool {
        let fits = start.checked_add(length).is_some();
        if length == 0 || !fits {
            return false;
        }
        if let Some(unit) = self.chip.crc32c_of(start, length) {
            return unit == crc;
        }
        let Some(state) = self.crc_update_range(CRC32C_INIT, start, length) else {
            return false;
        };
        crc32c_finish(state) == crc
    }

    /// Gives the CRC state after the `length` bytes from `start`, which the architecture layer reads
    /// [`CRC_CHUNK`] bytes at a time (SPH-SHIM-058, SPH-SHIM-062).
    fn crc_update_range(&mut self, state: u32, start: u32, length: u32) -> Option<u32> {
        let mut state = state;
        let mut chunk = [0u8; CRC_CHUNK];
        for index in 0..length.div_ceil(CRC_CHUNK_U32) {
            let done = index.saturating_mul(CRC_CHUNK_U32);
            let take = length.saturating_sub(done).min(CRC_CHUNK_U32);
            let Ok(take) = usize::try_from(take) else {
                return None;
            };
            let Some(part) = chunk.get_mut(..take) else {
                return None;
            };
            self.arch.read_bytes(start.saturating_add(done), part);
            state = crc32c_update(state, part);
        }
        Some(state)
    }

    /// Tells whether each task has a valid start point (SPH-SHIM-006).
    fn start_points_valid(&self) -> bool {
        for index in 0..self.task_count() {
            if self.start_of(TaskIndex(index)).is_none() {
                return false;
            }
        }
        true
    }

    /// Gives the start point of a task from its first two region records (SPH-SHIM-006).
    fn start_of(&self, task: TaskIndex) -> Option<StartPoint> {
        let (regions, count) = self.regions_of(task);
        let granted = regions.get(..count).unwrap_or(&[]);
        let Some([code, data]) = granted.first_chunk() else {
            return None;
        };
        let Some(table) = self.state.table else {
            return None;
        };
        let Some(entry) = table.task(task.0) else {
            return None;
        };
        start_point(code, data, entry.stack_bytes, self.arch.frame_bytes())
    }

    /// Gives the chip layer each region record of the image table, so that it prepares the
    /// peripherals of the tasks in one operation (SPH-PORT-063).
    fn prepare_peripherals(&mut self, table: &Table<'_>) {
        let mut regions = [NO_REGION; MAX_TABLE_REGIONS];
        let mut count = 0usize;
        for index in 0..table.header().region_count {
            let (Some(region), Some(slot)) = (table.region(index), regions.get_mut(count)) else {
                continue;
            };
            *slot = region;
            count = count.saturating_add(1);
        }
        self.chip
            .prepare_peripherals(regions.get(..count).unwrap_or(&[]));
    }

    /// Sets each writable region that is not a device region to zero (SPH-SHIM-004).
    fn zero_writable_regions(&mut self, table: &Table<'_>) {
        for index in 0..table.header().region_count {
            let Some(region) = table.region(index) else {
                continue;
            };
            if zeroed_at_boot(&region) {
                self.arch.zero(region.base, region.size);
            }
        }
    }

    /// Sets the data region of a restarted task, which holds its stack, and each region that it
    /// shares, to zero (SPH-SHIM-042, SPH-SHIM-043). A cell that the task writes keeps its value: it
    /// is the published state that other tasks read.
    fn zero_restarted(&mut self, task: TaskIndex) {
        let (regions, count) = self.regions_of(task);
        let granted = regions.get(..count).unwrap_or(&[]);
        // The second record is the data region, as for the start point (SPH-SHIM-006).
        if let Some(data) = granted.get(1) {
            self.arch.zero(data.base, data.size);
        }
        for region in granted {
            if zeroed_at_restart(region) {
                self.arch.zero(region.base, region.size);
            }
        }
    }

    /// Decodes and checks the system call of the running task (SPH-SHIM-010, SPH-SHIM-015).
    fn syscall(&mut self) {
        let Some(task) = self.state.running else {
            self.enter_safe_state();
            return;
        };
        let words = self.arch.call_words(task);
        let Some(decoded) = decode_call(&words) else {
            self.fault(task, FaultKind::SyscallViolation);
            return;
        };
        let (regions, count) = self.regions_of(task);
        let granted = regions.get(..count).unwrap_or(&[]);
        let outbox_ok = in_regions(granted, &decoded.outbox, REGION_READ);
        let inbox_ok = in_regions(granted, &decoded.inbox, REGION_WRITE);
        if !(outbox_ok && inbox_ok) {
            self.fault(task, FaultKind::MemoryAccess);
            return;
        }
        if let Some(slot) = self.state.buffers.get_mut(task.as_usize()) {
            *slot = Buffers {
                outbox: decoded.outbox,
                inbox: decoded.inbox,
            };
        }
        self.step_syscall(task, decoded.call);
    }

    fn step_syscall(&mut self, task: TaskIndex, call: Syscall) {
        self.step(EventKind::Syscall { task, call });
    }

    /// Gives a fault of the running task to the kernel core (SPH-SHIM-011, SPH-SHIM-012).
    fn task_fault(&mut self, kind: Option<FaultKind>) {
        let (Some(task), Some(kind)) = (self.state.running, kind) else {
            self.enter_safe_state();
            return;
        };
        self.fault(task, kind);
    }

    fn fault(&mut self, task: TaskIndex, kind: FaultKind) {
        self.step(EventKind::Fault { task, kind });
    }

    /// Gives an alarm event, or sets the alarm again when it fired early (SPH-SHIM-014).
    fn alarm(&mut self) {
        let Some(alarm_us) = self.state.alarm_us else {
            self.chip.set_alarm(None);
            return;
        };
        let now = self.chip.now_us();
        if now < alarm_us {
            self.chip.set_alarm(Some(alarm_us));
            return;
        }
        self.step(EventKind::Alarm);
    }

    /// Gives the kernel core the event of each pending source of line `line` that the last outcome
    /// does not mask, and holds each masked one (SPH-SHIM-048, SPH-SHIM-049). An outcome between two
    /// events can mask a later source; the shim core then holds it, so the kernel core never sees a
    /// masked interrupt (SPH-KRN-006).
    fn sources(&mut self, line: u8, pending: Sources) {
        let (records, count) = self.records();
        let records = records.get(..count).unwrap_or(&[]);
        let delivery = deliver(
            records,
            line,
            pending,
            self.state.masked_irqs,
            self.state.held_sources,
        );
        self.state.held_sources = delivery.held;
        for (index, record) in records.iter().enumerate() {
            let bit = record_bit(index);
            if delivery.give & bit == 0 || self.state.halted {
                continue;
            }
            if self.state.masked_irqs & bit != 0 {
                self.state.held_sources |= bit;
                continue;
            }
            self.step(EventKind::Interrupt { irq: record.irq });
        }
    }

    /// Gives the kernel core the event, applies the outcome, and then gives the event of each held
    /// source that the outcome unmasked, one at a time (SPH-SHIM-049). Each pass clears one held
    /// record, so the passes end within the number of records.
    fn step(&mut self, kind: EventKind) {
        self.give(kind);
        for _ in 0..MAX_IRQ_RECORDS {
            let release = released(self.state.held_sources, self.state.masked_irqs);
            if release == 0 || self.state.halted {
                return;
            }
            let index = release.trailing_zeros();
            self.state.held_sources &= !IrqMask::from(1u8).checked_shl(index).unwrap_or(0);
            let (records, count) = self.records();
            let Ok(index) = usize::try_from(index) else {
                continue;
            };
            if index >= count {
                continue;
            }
            let Some(record) = records.get(index).copied() else {
                continue;
            };
            self.give(EventKind::Interrupt { irq: record.irq });
        }
    }

    /// Gives the kernel core one event and applies its outcome.
    fn give(&mut self, kind: EventKind) {
        let time_us = self.chip.now_us();
        let event = Event { time_us, kind };
        let outcome = self.state.kernel.step(event);
        #[cfg(feature = "monitor")]
        {
            self.state.last = Some((event, outcome));
        }
        self.apply(&outcome);
    }

    /// Takes the event that the shim core last gave the kernel core, and its outcome, for the
    /// system monitor (SPH-DBG-060). A trap that gave no event leaves `None`.
    #[cfg(feature = "monitor")]
    pub fn take_last(&mut self) -> Option<(Event, Outcome)> {
        self.state.last.take()
    }

    /// Gives the wait state of each task and the fault of each stopped task, for the system
    /// monitor (SPH-DBG-060).
    #[cfg(feature = "monitor")]
    pub fn snapshot(&self) -> hs_sophron_kernel::Snapshot {
        self.state.kernel.snapshot()
    }

    /// Applies an outcome in the order of SPH-SHIM-020.
    fn apply(&mut self, outcome: &Outcome) {
        if outcome.safe_state {
            self.enter_safe_state();
            return;
        }
        self.reset_tasks(outcome.reset, Start::Restart);
        if self.state.halted {
            return;
        }
        if let Some(transfer) = outcome.transfer {
            let copied = self.copy(transfer);
            if !copied {
                self.enter_safe_state();
                return;
            }
        }
        self.apply_masks(outcome.masked_irqs);
        self.state.alarm_us = outcome.alarm_us;
        self.chip.set_alarm(outcome.alarm_us);
        let self_test = outcome.result == Some(SyscallReturn::SelfTestGranted);
        if let (Some(task), Some(result), false) = (outcome.run, outcome.result, self_test) {
            self.arch.write_result(task, &encode_return(&result));
        }
        self.resume(outcome.run, self_test);
    }

    /// Sets each task of `reset` to its entry point, with the start kind (SPH-SHIM-028). On a
    /// restart, the chip layer first resets the peripherals of the task (SPH-SUP-011), the shim core
    /// clears the interrupts of the earlier run (SPH-SHIM-055), and sets the memory of the earlier run
    /// to zero (SPH-SHIM-042, SPH-SHIM-043).
    fn reset_tasks(&mut self, reset: TaskMask, kind: Start) {
        for index in 0..self.task_count() {
            let task = TaskIndex(index);
            if reset & task.bit() == 0 {
                continue;
            }
            let Some(point) = self.start_of(task) else {
                self.enter_safe_state();
                return;
            };
            if let Start::Restart = kind {
                self.chip.reset_peripherals(task);
                self.clear_interrupts(task);
                self.zero_restarted(task);
            }
            self.arch
                .reset_context(task, point.entry, point.stack, kind);
            if let Some(slot) = self.state.buffers.get_mut(task.as_usize()) {
                *slot = Buffers::EMPTY;
            }
        }
    }

    /// Clears the pending state of each interrupt and each source of a restarted task, so that the
    /// new run gets no event of the earlier run (SPH-SHIM-055). The shared controller is cleared
    /// before the controller of the processor: a pending bit of a shared controller holds the line
    /// of the processor asserted. A source of another task that the read of a divided line raises is
    /// held, and the shim core gives it after the outcome.
    fn clear_interrupts(&mut self, task: TaskIndex) {
        let (records, count) = self.records();
        let records = records.get(..count).unwrap_or(&[]);
        let owned = self.owned_records(task);
        let mut held = held_after_clear(records, 0, 0, owned, self.state.held_sources);
        for (index, record) in records.iter().enumerate() {
            if owned & record_bit(index) == 0 {
                continue;
            }
            if let Some((line, _)) = record.source {
                let pending = self.chip.pending_sources(line).unwrap_or(0);
                held = held_after_clear(records, line, pending, owned, held);
                self.arch.clear_pending(line);
                continue;
            }
            self.chip.acknowledge(record.irq);
            self.arch.clear_pending(record.irq);
        }
        self.state.held_sources = held;
    }

    /// Gives the interrupt records of the image table that task `task` owns, one bit for each record.
    fn owned_records(&self, task: TaskIndex) -> IrqMask {
        let Some(table) = self.state.table else {
            return 0;
        };
        let mut owned = 0;
        for index in 0..table.header().irq_count {
            let Some(entry) = table.irq(index) else {
                continue;
            };
            if entry.owner == task.0 {
                owned |= record_bit(usize::from(index));
            }
        }
        owned
    }

    /// Copies the bytes of a transfer (SPH-SHIM-021). Gives false when the length is outside one
    /// of the two buffers: the kernel core broke its contract.
    fn copy(&mut self, transfer: Transfer) -> bool {
        let (Some(source), Some(target)) = (
            self.state.buffers.get(transfer.from.as_usize()),
            self.state.buffers.get(transfer.to.as_usize()),
        ) else {
            return false;
        };
        let (outbox, inbox) = (source.outbox, target.inbox);
        let within = transfer.len <= outbox.len && transfer.len <= inbox.len;
        if !within {
            return false;
        }
        self.arch.copy(outbox.addr, inbox.addr, transfer.len);
        true
    }

    /// Enables each interrupt line of the image table that the outcome does not mask: an interrupt
    /// by its own record, and a divided line while one of its sources is not masked (SPH-SHIM-023).
    fn apply_masks(&mut self, masked: IrqMask) {
        let changed = masked ^ self.state.masked_irqs;
        self.state.masked_irqs = masked;
        let (records, count) = self.records();
        let records = records.get(..count).unwrap_or(&[]);
        for (index, record) in records.iter().enumerate() {
            if changed & record_bit(index) == 0 {
                continue;
            }
            let line = if let Some((line, _)) = record.source {
                line
            } else {
                record.irq
            };
            self.arch.set_irq(line, line_enabled(records, line, masked));
        }
    }

    /// Gives the interrupt records of the image table, each with the line and the bit of its source
    /// when the chip layer divides its line (SPH-PORT-066), and their number.
    fn records(&self) -> ([Record; MAX_IRQ_RECORDS], usize) {
        let mut records = [NO_RECORD; MAX_IRQ_RECORDS];
        let mut count: usize = 0;
        let Some(table) = self.state.table else {
            return (records, 0);
        };
        for (index, slot) in records
            .iter_mut()
            .enumerate()
            .take(usize::from(table.header().irq_count))
        {
            let Ok(index) = u8::try_from(index) else {
                continue;
            };
            let Some(entry) = table.irq(index) else {
                continue;
            };
            *slot = Record {
                irq: entry.irq,
                source: self.chip.source_of(entry.irq),
            };
            count = count.saturating_add(1);
        }
        (records, count)
    }

    /// Programs the regions of the task to run, then selects it (SPH-SHIM-022). The first time,
    /// it reads the regions back before the task runs, and enters the safe state when a register
    /// does not hold its value (SPH-SHIM-059). For a granted self-test call, the shim core runs the
    /// step after it programs the regions, so that a step of the architecture layer reads the region
    /// plan of the caller, and writes the result of the step as the result of the call
    /// (SPH-SHIM-060).
    fn resume(&mut self, run: Option<TaskIndex>, self_test: bool) {
        self.state.running = run;
        let Some(task) = run else {
            self.arch.select(None);
            return;
        };
        let (regions, count) = self.regions_of(task);
        let granted = regions.get(..count).unwrap_or(&[]);
        self.arch.program_regions(granted);
        if !self.state.regions_read_back {
            self.state.regions_read_back = true;
            if !self.arch.read_back_regions(granted) {
                self.enter_safe_state();
                return;
            }
        }
        if self_test {
            let step = self.run_self_test(granted);
            let result = SyscallReturn::SelfTest(step);
            self.arch.write_result(task, &encode_return(&result));
        }
        self.arch.select(Some(task));
    }

    /// Gives the region records of a task, and their number.
    fn regions_of(&self, task: TaskIndex) -> ([RegionEntry; MAX_REGIONS], usize) {
        let mut regions = [NO_REGION; MAX_REGIONS];
        let mut count: usize = 0;
        let Some(table) = self.state.table else {
            return (regions, 0);
        };
        let Some(entry) = table.task(task.0) else {
            return (regions, 0);
        };
        for (offset, slot) in regions
            .iter_mut()
            .enumerate()
            .take(usize::from(entry.region_count))
        {
            let Ok(offset) = u8::try_from(offset) else {
                continue;
            };
            let Some(region) = table.region(entry.first_region.saturating_add(offset)) else {
                continue;
            };
            *slot = region;
            count = count.saturating_add(1);
        }
        (regions, count)
    }

    fn task_count(&self) -> u8 {
        let Some(table) = self.state.table else {
            return 0;
        };
        table.header().task_count
    }

    /// Enters the safe state and stays in it (SPH-SHIM-025). No step before the safe-state operation
    /// of the chip layer reads a record of the image table: the secret regions are those that the
    /// boot found, none before the boot checked the images, so that the safe state writes no address
    /// of a table that it refused. The masks follow where the operation returns; a chip layer for
    /// hardware stops the processor with interrupts disabled (SPH-PORT-061). The chip layer sets the
    /// secret regions to zero after the outputs are inactive (SPH-PORT-100).
    fn enter_safe_state(&mut self) {
        self.state.halted = true;
        self.state.alarm_us = None;
        self.chip.set_alarm(None);
        self.state.running = None;
        self.arch.select(None);
        self.chip.enter_safe_state(self.state.secrets.as_slice());
        self.apply_masks(IrqMask::MAX);
    }
}

/// The number of bytes of an image that the shim core reads at one time for its CRC (SPH-SHIM-058).
const CRC_CHUNK: usize = 64;
/// [`CRC_CHUNK`] as a word.
const CRC_CHUNK_U32: u32 = 64;

/// The largest number of region records of an image table: the count is one byte.
const MAX_TABLE_REGIONS: usize = 255;

/// The largest number of interrupt records of an image table: the masks of the kernel core have one
/// bit for each record.
const MAX_IRQ_RECORDS: usize = MAX_INTERRUPTS;

const NO_RECORD: Record = Record {
    irq: 0,
    source: None,
};

/// Gives the mask bit of interrupt record `index`, as the kernel core numbers it, or 0 for an index
/// not below the interrupt capacity.
fn record_bit(index: usize) -> IrqMask {
    irq_bit(index)
}

/// The largest number of image areas: the kernel image, the image table and one image for each task.
const MAX_IMAGE_AREAS: usize = MAX_TASKS + 2;

const NO_AREA: Area = Area { base: 0, size: 0 };

/// Gives the area of the bytes of the image table: the bytes that its CRC covers, and the CRC
/// field after them (SPH-BLD-049).
fn table_area(table: &Table<'_>) -> Area {
    let covered = table.crc_covered();
    Area {
        base: u32::try_from(covered.as_ptr().addr()).unwrap_or(0),
        size: u32::try_from(covered.len().saturating_add(TABLE_CRC_BYTES)).unwrap_or(0),
    }
}

/// The length of the CRC field at the end of the image table (SPH-BLD-049).
const TABLE_CRC_BYTES: usize = 4;

const NO_REGION: RegionEntry = RegionEntry {
    base: 0,
    size: 0,
    attributes: 0,
};

/// Tells whether each region record of the table lies inside an area that the task that holds it
/// may reach, with the task memory areas of the family and of the board in `boot`, and the areas
/// of the chip layer (SPH-SHIM-072, SPH-PORT-111).
fn regions_permitted<C: Chip>(table: &Table<'_>, boot: &BootAreas<'_>) -> bool {
    let areas = TaskAreas {
        memory: boot.memory,
        chip: DeviceAreas {
            all: C::TASK_PERIPHERAL_AREAS,
            safety: C::SAFETY_TASK_AREAS,
            read_only: C::READ_ONLY_AREAS,
        },
        board: boot.board,
    };
    table_regions_permitted(table, &areas)
}

/// Tells whether each region record of `table` lies inside an area of `areas` that the task that
/// holds it may reach (SPH-SHIM-072). The boot of the shim core makes this check; a test of a system
/// makes it with the table and the areas of that system.
pub fn table_regions_permitted(table: &Table<'_>, areas: &TaskAreas<'_>) -> bool {
    for index in 0..table.header().region_count {
        let Some(region) = table.region(index) else {
            return false;
        };
        let Some(safety_task) = held_by_safety_tasks_only(table, index) else {
            return false;
        };
        if !region_permitted(&region, safety_task, areas) {
            return false;
        }
    }
    true
}

/// Tells whether a task holds region record `index` and each task that holds it is a safety task,
/// or gives `None` when a task record does not read (SPH-SHIM-072).
fn held_by_safety_tasks_only(table: &Table<'_>, index: u8) -> Option<bool> {
    let mut held = false;
    let mut safety_only = true;
    for task_index in 0..table.header().task_count {
        let Some(task) = table.task(task_index) else {
            return None;
        };
        let end = u16::from(task.first_region).saturating_add(u16::from(task.region_count));
        let holds = index >= task.first_region && u16::from(index) < end;
        held = held || holds;
        safety_only = safety_only && !(holds && task.band != Band::Safety);
    }
    Some(held && safety_only)
}

fn region_capacity() -> u8 {
    u8::try_from(MAX_REGIONS).unwrap_or(u8::MAX)
}
