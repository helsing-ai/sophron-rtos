// @relation(SPH-DBG-040, SPH-DBG-041, SPH-DBG-042, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The decisions of the proxy, without input or output: which packets it answers itself, and what
//! it answers.
//!
//! The proxy answers the thread packets of the debugger: the thread list, the thread names, the
//! current thread, and the registers of a selected thread. It reads the kernel state only when the
//! core is halted. It passes each other packet to the server below without a change (SPH-DBG-042).
//! Thread 1 is the context that runs on the core, and thread `n + 2` is task `n`.

use crate::layout::{Layout, SavedContext, words};
use crate::rsp::hex;
use crate::threads::{BASIC_FRAME_BYTES, FP_EXTENSION_BYTES, Registers, task_registers};

/// The thread identifier of the context that runs on the core.
pub const CORE_THREAD: u32 = 1;
/// The number of registers in the `g` packet of the server: r0 to r15 and xPSR (SPH-DBG-041).
const CORE_REGISTER_COUNT: usize = 17;
/// The register number of xPSR in the target description of the server.
pub const XPSR_REGNUM: u32 = 25;
/// The exception number field of xPSR: zero in thread mode.
const EXCEPTION_MASK: u32 = 0x1FF;
/// The register numbers of d0 to d15 and of FPSCR in the target description of a server whose core
/// has a floating-point unit. They follow xPSR.
const D0_REGNUM: u32 = 26;
const D15_REGNUM: u32 = 41;
const FPSCR_REGNUM: u32 = 42;
/// The register numbers of the stack pointers when the core has a floating-point unit. The target
/// description of the server gives the numbers, and the proxy learns them (see
/// [`Proxy::observe`]).
const MSP_REGNUM: u32 = 43;
const PSP_REGNUM: u32 = 44;
/// The names of the stack pointers in a target description: the active ones, and the banked ones
/// of the security extension.
const STACK_POINTER_NAMES: [&str; 6] = ["msp", "psp", "msp_ns", "psp_ns", "msp_s", "psp_s"];

/// The register numbers of the stack pointers in the target description of the server.
#[derive(Clone, Debug, PartialEq, Eq)]
struct StackRegisters {
    /// The register number of the main stack pointer, which is the first of the system registers.
    msp: u32,
    /// The register number of each stack pointer.
    all: Vec<u32>,
}

impl StackRegisters {
    /// Tells whether the target description holds d0 to d15 and FPSCR. They are between xPSR and
    /// the system registers, so the main stack pointer follows them.
    fn has_fpu(&self) -> bool {
        self.msp > FPSCR_REGNUM
    }
}

/// The memory reads that the proxy needs from the server below.
pub trait Memory {
    /// Reads `length` bytes at `address`, or gives `None` when the server refuses the read.
    fn read(&mut self, address: u32, length: u32) -> Option<Vec<u8>>;

    /// Reads the xPSR of the core, or gives `None` when the server refuses the read.
    fn core_xpsr(&mut self) -> Option<u32>;
}

/// The state of a session.
#[derive(Debug)]
pub struct Proxy {
    layout: Layout,
    stack_registers: StackRegisters,
    names: Vec<String>,
    halted: bool,
    selected: u32,
    listed: bool,
}

/// What the proxy does with a packet of the debugger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Answer the debugger with this payload.
    Answer(Vec<u8>),
    /// Pass the packet to the server below.
    Forward,
}

impl Proxy {
    /// Creates a session for the tasks with `names`, in task order, and the kernel state at
    /// `layout`.
    pub fn new(layout: Layout, names: Vec<String>) -> Proxy {
        Proxy {
            layout,
            stack_registers: StackRegisters {
                msp: MSP_REGNUM,
                all: vec![MSP_REGNUM, PSP_REGNUM],
            },
            names,
            halted: true,
            selected: CORE_THREAD,
            listed: false,
        }
    }

    /// Notes a reply of the server to a packet that the proxy forwarded. A part of the target
    /// description gives the register numbers of the stack pointers, which depend on whether the
    /// core has a floating-point unit.
    pub fn observe(&mut self, packet: &[u8], reply: &[u8]) {
        if !packet.starts_with(b"qXfer:features:read:") {
            return;
        }
        let text = String::from_utf8_lossy(reply);
        let found: Vec<u32> = STACK_POINTER_NAMES
            .iter()
            .filter_map(|name| regnum_of(&text, name))
            .collect();
        if found.is_empty() {
            return;
        }
        if let Some(msp) = regnum_of(&text, "msp") {
            self.stack_registers = StackRegisters {
                msp,
                all: Vec::new(),
            };
        }
        self.stack_registers.all.extend(found);
    }

    /// Notes that the debugger resumed the core.
    pub fn resumed(&mut self) {
        self.halted = false;
    }

    /// Notes that the core stopped. The stop reply of the server names thread 1.
    pub fn stopped(&mut self) {
        self.halted = true;
        self.selected = CORE_THREAD;
    }

    /// Gives the thread of a task index.
    fn thread_of(index: usize) -> u32 {
        u32::try_from(index).unwrap_or(u32::MAX).saturating_add(2)
    }

    /// Gives the task index of a thread, or `None` for the core thread.
    fn task_of(thread: u32) -> Option<u32> {
        thread.checked_sub(2)
    }

    /// Decides what to do with one packet of the debugger.
    pub fn handle(&mut self, packet: &[u8], memory: &mut impl Memory) -> Action {
        if !self.halted {
            return Action::Forward;
        }
        let text = String::from_utf8_lossy(packet);
        match text.as_ref() {
            "qfThreadInfo" => self.thread_list(),
            "qsThreadInfo" => Action::Answer(b"l".to_vec()),
            "qC" => Action::Answer(format!("QC{:x}", self.selected).into_bytes()),
            "g" => self.registers(memory),
            _ => self.handle_argument(&text, memory),
        }
    }

    fn handle_argument(&mut self, text: &str, memory: &mut impl Memory) -> Action {
        if let Some(thread) = text.strip_prefix("Hg") {
            return self.select(thread);
        }
        if text.starts_with("Hc") {
            return Action::Answer(b"OK".to_vec());
        }
        if let Some(thread) = text.strip_prefix("qThreadExtraInfo,") {
            return self.extra_info(thread);
        }
        if let Some(thread) = text.strip_prefix('T') {
            return self.alive(thread);
        }
        if let Some(number) = text.strip_prefix('p') {
            return self.register(number, memory);
        }
        let task_selected = Proxy::task_of(self.selected).is_some();
        let writes_registers = text.starts_with('G') || text.starts_with('P');
        if task_selected && writes_registers {
            return Action::Answer(b"E01".to_vec());
        }
        Action::Forward
    }

    fn thread_list(&mut self) -> Action {
        self.listed = true;
        let mut list = format!("m{CORE_THREAD:x}");
        for index in 0..self.names.len() {
            list.push_str(&format!(",{:x}", Proxy::thread_of(index)));
        }
        Action::Answer(list.into_bytes())
    }

    fn select(&mut self, thread: &str) -> Action {
        let thread = u32::from_str_radix(thread, 16).unwrap_or(CORE_THREAD);
        let valid = thread == 0 || thread == CORE_THREAD || self.is_task(thread);
        if !valid {
            return Action::Answer(b"E01".to_vec());
        }
        self.selected = if thread == 0 { CORE_THREAD } else { thread };
        Action::Answer(b"OK".to_vec())
    }

    fn is_task(&self, thread: u32) -> bool {
        Proxy::task_of(thread)
            .is_some_and(|task| usize::try_from(task).is_ok_and(|task| task < self.names.len()))
    }

    fn alive(&self, thread: &str) -> Action {
        let thread = u32::from_str_radix(thread, 16).unwrap_or(0);
        if thread == CORE_THREAD || self.is_task(thread) {
            return Action::Answer(b"OK".to_vec());
        }
        Action::Answer(b"E01".to_vec())
    }

    fn extra_info(&self, thread: &str) -> Action {
        let thread = u32::from_str_radix(thread, 16).unwrap_or(0);
        let name = match Proxy::task_of(thread) {
            None => String::from("core"),
            Some(task) => self
                .names
                .get(usize::try_from(task).unwrap_or(usize::MAX))
                .cloned()
                .unwrap_or_default(),
        };
        Action::Answer(hex(name.as_bytes()).into_bytes())
    }

    /// Gives the registers of the selected task. Gives `None` for the core thread, and for the
    /// task that runs on the core in thread mode, whose registers are in the core. In handler mode
    /// no task runs: the trap entry saved the current task, so its registers are in its saved
    /// context and its frame.
    fn task_registers(&self, memory: &mut impl Memory) -> Option<Option<Registers>> {
        let task = Proxy::task_of(self.selected)?;
        let in_thread_mode = memory
            .core_xpsr()
            .is_some_and(|xpsr| xpsr & EXCEPTION_MASK == 0);
        if in_thread_mode && running_task(&self.layout, memory) == Some(task) {
            return None;
        }
        Some(read_task(&self.layout, task, memory))
    }

    fn registers(&self, memory: &mut impl Memory) -> Action {
        match self.task_registers(memory) {
            None => Action::Forward,
            Some(None) => Action::Answer(b"E01".to_vec()),
            Some(Some(registers)) => Action::Answer(g_payload(&registers).into_bytes()),
        }
    }

    fn register(&self, number: &str, memory: &mut impl Memory) -> Action {
        let Ok(number) = u32::from_str_radix(number, 16) else {
            return Action::Forward;
        };
        match self.task_registers(memory) {
            None => Action::Forward,
            Some(None) => Action::Answer(b"E01".to_vec()),
            Some(Some(registers)) => {
                Action::Answer(p_payload(&registers, number, &self.stack_registers).into_bytes())
            }
        }
    }
}

/// Gives the slot index of the context that runs on the core, from the pointer to the current
/// context.
fn running_task(layout: &Layout, memory: &mut impl Memory) -> Option<u32> {
    let pointer = words(&memory.read(layout.current, 4)?).first().copied()?;
    layout.index_of(pointer)
}

/// Reads the registers of a task from its saved context and its exception frame.
fn read_task(layout: &Layout, task: u32, memory: &mut impl Memory) -> Option<Registers> {
    let address = layout.context_address(task);
    let bytes = memory.read(address, layout.context_bytes)?;
    let context = SavedContext::decode(layout.arch, &bytes)?;
    let frame_words = words(&memory.read(context.psp, BASIC_FRAME_BYTES)?);
    let frame: [u32; 8] = frame_words.try_into().ok()?;
    let extension = if context.has_fp_frame() {
        words(&memory.read(
            context.psp.wrapping_add(BASIC_FRAME_BYTES),
            FP_EXTENSION_BYTES,
        )?)
    } else {
        Vec::new()
    };
    Some(task_registers(&context, &frame, &extension))
}

/// Gives the `g` payload in the register order of the server: r0 to r15, then xPSR.
fn g_payload(registers: &Registers) -> String {
    let mut words = registers.core.to_vec();
    words.push(registers.xpsr);
    debug_assert_eq!(words.len(), CORE_REGISTER_COUNT);
    words.iter().map(|word| hex(&word.to_le_bytes())).collect()
}

/// Gives the `p` payload of one register. A register that the task state does not hold reads as
/// unavailable, with the width of the register.
fn p_payload(registers: &Registers, number: u32, stack: &StackRegisters) -> String {
    // A task runs in thread mode on the process stack, so its stack pointer is the process stack
    // pointer. The unwinder of the debugger reads each other stack pointer, main or banked, as the
    // same value.
    if stack.all.contains(&number) {
        return word_hex(registers.core.get(13).copied());
    }
    if !stack.has_fpu() && number > XPSR_REGNUM {
        return String::from("xxxxxxxx");
    }
    match number {
        0..=15 => word_hex(
            registers
                .core
                .get(usize::try_from(number).unwrap_or(usize::MAX))
                .copied(),
        ),
        XPSR_REGNUM => word_hex(Some(registers.xpsr)),
        D0_REGNUM..=D15_REGNUM => {
            let pair = (number - D0_REGNUM) as usize * 2;
            let words = registers
                .fpu
                .and_then(|fpu| Some([*fpu.s.get(pair)?, *fpu.s.get(pair + 1)?]));
            match words {
                Some([low, high]) => {
                    format!("{}{}", hex(&low.to_le_bytes()), hex(&high.to_le_bytes()))
                }
                None => String::from("xxxxxxxxxxxxxxxx"),
            }
        }
        FPSCR_REGNUM => word_hex(registers.fpu.map(|fpu| fpu.fpscr)),
        _ => String::from("xxxxxxxx"),
    }
}

/// Gives the `regnum` attribute of the register `name` in a part of a target description.
fn regnum_of(description: &str, name: &str) -> Option<u32> {
    let start = description.find(&format!("<reg name=\"{name}\""))?;
    let element = description.get(start..)?.split('>').next()?;
    let value = element.split("regnum=\"").nth(1)?.split('"').next()?;
    value.parse().ok()
}

fn word_hex(word: Option<u32>) -> String {
    match word {
        Some(word) => hex(&word.to_le_bytes()),
        None => String::from("xxxxxxxx"),
    }
}

/// Tells whether a packet resumes the core.
pub fn resumes(packet: &[u8]) -> bool {
    let continues = matches!(packet.first(), Some(b'c' | b'C' | b's' | b'S'));
    let vcont = packet.starts_with(b"vCont;");
    continues || vcont
}

/// Removes a feature from a `qSupported` list.
fn without_features(packet: &[u8], features: &[&str]) -> Vec<u8> {
    let text = String::from_utf8_lossy(packet);
    let (head, list) = text
        .split_once(':')
        .map_or((text.as_ref(), ""), |(head, list)| (head, list));
    let kept: Vec<&str> = list
        .split(';')
        .filter(|feature| !feature.is_empty() && !features.contains(feature))
        .collect();
    if list.is_empty() {
        return text.into_owned().into_bytes();
    }
    format!("{head}:{}", kept.join(";")).into_bytes()
}

/// Rewrites a packet of the debugger before the proxy forwards it. The server below has one thread,
/// so the proxy does not let the debugger enable multiprocess thread identifiers, and sends each
/// resume action to that thread. Each task stops and resumes with the core (SPH-DBG-042).
pub fn rewrite_request(packet: &[u8]) -> Vec<u8> {
    if packet.starts_with(b"qSupported") {
        return without_features(packet, &["multiprocess+"]);
    }
    if packet.starts_with(b"vCont;") {
        let text = String::from_utf8_lossy(packet);
        let actions: Vec<&str> = text
            .trim_start_matches("vCont;")
            .split(';')
            .map(|action| action.split(':').next().unwrap_or(action))
            .collect();
        return format!("vCont;{}", actions.join(";")).into_bytes();
    }
    packet.to_vec()
}

/// Rewrites the reply of the server to a `qSupported` packet. The proxy keeps the acknowledgement
/// mode, because it acknowledges each packet on both sides.
pub fn rewrite_supported_reply(reply: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(reply);
    text.split(';')
        .filter(|feature| *feature != "QStartNoAckMode+" && *feature != "multiprocess+")
        .collect::<Vec<_>>()
        .join(";")
        .into_bytes()
}
