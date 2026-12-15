// @relation(SPH-DBG-040, SPH-DBG-041, SPH-DBG-042, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the decisions of the proxy against synthetic target memory.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_gdb::layout::{Arch, Layout};
use hs_sophron_gdb::proxy::{
    Action, Memory, Proxy, resumes, rewrite_request, rewrite_supported_reply,
};
use hs_sophron_gdb::rsp::{Reader, Unit, frame, hex, unhex};
use std::collections::BTreeMap;

const CONTEXTS: u32 = 0x2000_1000;
const PSP: u32 = 0x2001_0f00;
/// The size of a saved context of `armv7m-hf`.
const CONTEXT_BYTES: u64 = 108;

/// Target memory as words, with a count of the reads.
#[derive(Default)]
struct FakeMemory {
    words: BTreeMap<u32, u32>,
    reads: u32,
    /// The xPSR of the core: the exception number in bits 0 to 8, zero in thread mode.
    xpsr: u32,
}

impl Memory for FakeMemory {
    fn read(&mut self, address: u32, length: u32) -> Option<Vec<u8>> {
        self.reads += 1;
        let mut bytes = Vec::new();
        for offset in (0..length).step_by(4) {
            bytes.extend_from_slice(&self.words.get(&(address + offset))?.to_le_bytes());
        }
        Some(bytes)
    }

    fn core_xpsr(&mut self) -> Option<u32> {
        self.reads += 1;
        Some(self.xpsr)
    }
}

/// The address of the pointer to the current context.
const CURRENT: u32 = 0x2000_2000;

/// Memory with the saved context of task 1 and its basic frame. Task 2 runs on the core.
fn memory() -> FakeMemory {
    let mut memory = FakeMemory::default();
    memory.words.insert(
        CURRENT,
        CONTEXTS + 2 * u32::try_from(CONTEXT_BYTES).unwrap(),
    );
    let context = CONTEXTS + u32::try_from(CONTEXT_BYTES).unwrap();
    let mut words = vec![4, 5, 6, 7, 8, 9, 10, 11, PSP, 1, 0xFFFF_FFFD];
    words.extend([0u32; 16]);
    for (index, word) in words.iter().enumerate() {
        memory
            .words
            .insert(context + 4 * u32::try_from(index).unwrap(), *word);
    }
    for (index, word) in [0u32, 1, 2, 3, 12, 0x0004_4011, 0x0004_4020, 0x0100_0000]
        .iter()
        .enumerate()
    {
        memory
            .words
            .insert(PSP + 4 * u32::try_from(index).unwrap(), *word);
    }
    memory
}

fn proxy() -> Proxy {
    let layout = Layout {
        arch: Arch::Armv7mHf,
        context_bytes: 108,
        contexts: CONTEXTS,
        current: CURRENT,
    };
    Proxy::new(
        layout,
        vec![
            String::from("supervisor"),
            String::from("console"),
            String::from("hello"),
        ],
    )
}

fn answer(action: Action) -> String {
    match action {
        Action::Answer(payload) => String::from_utf8(payload).unwrap(),
        Action::Forward => panic!("the proxy forwarded the packet"),
    }
}

/// @relation(SPH-DBG-040, scope=function, role=Verifies)
#[test]
fn each_task_is_a_thread_with_its_name() {
    let mut proxy = proxy();
    let mut memory = memory();
    assert_eq!(
        answer(proxy.handle(b"qfThreadInfo", &mut memory)),
        "m1,2,3,4"
    );
    assert_eq!(answer(proxy.handle(b"qsThreadInfo", &mut memory)), "l");
    let name = answer(proxy.handle(b"qThreadExtraInfo,3", &mut memory));
    assert_eq!(unhex(name.as_bytes()).unwrap(), b"console");
    let core = answer(proxy.handle(b"qThreadExtraInfo,1", &mut memory));
    assert_eq!(unhex(core.as_bytes()).unwrap(), b"core");
    assert_eq!(answer(proxy.handle(b"T4", &mut memory)), "OK");
    assert_eq!(answer(proxy.handle(b"T9", &mut memory)), "E01");
}

/// Gives the words of a `g` reply.
fn g_words(reply: &str) -> Vec<u32> {
    unhex(reply.as_bytes())
        .unwrap()
        .chunks(4)
        .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()))
        .collect()
}

/// @relation(SPH-DBG-041, scope=function, role=Verifies)
#[test]
fn registers_of_a_selected_task_come_from_its_saved_context() {
    let mut proxy = proxy();
    let mut memory = memory();
    assert_eq!(answer(proxy.handle(b"Hg3", &mut memory)), "OK");
    assert_eq!(answer(proxy.handle(b"qC", &mut memory)), "QC3");
    let words = g_words(&answer(proxy.handle(b"g", &mut memory)));
    assert_eq!(words.len(), 17);
    assert_eq!(&words[..13], &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
    assert_eq!(words[13], PSP + 32);
    assert_eq!(words[15], 0x0004_4020);
    assert_eq!(words[16], 0x0100_0000);
}

/// @relation(SPH-DBG-041, scope=function, role=Verifies)
#[test]
fn single_registers_of_a_task_are_given_and_never_written() {
    let mut proxy = proxy();
    let mut memory = memory();
    assert_eq!(answer(proxy.handle(b"Hg3", &mut memory)), "OK");
    assert_eq!(
        answer(proxy.handle(b"pf", &mut memory)),
        hex(&0x0004_4020u32.to_le_bytes())
    );
    assert_eq!(
        answer(proxy.handle(b"p1a", &mut memory)),
        "xxxxxxxxxxxxxxxx",
        "d0 is not saved"
    );
    assert_eq!(
        answer(proxy.handle(b"p2c", &mut memory)),
        hex(&(PSP + 32).to_le_bytes()),
        "psp is the stack pointer of the task"
    );
    assert_eq!(
        answer(proxy.handle(b"G00", &mut memory)),
        "E01",
        "a task register is not written"
    );
}

/// The target description part of a core without a floating-point unit, as QEMU gives it for the
/// Cortex-M33 of mps3-an524.
const M_SYSTEM_NO_FPU: &[u8] =
    b"l<?xml version=\"1.0\"?><feature name=\"org.gnu.gdb.arm.m-system\">\
<reg name=\"msp\" bitsize=\"32\" regnum=\"26\" type=\"int\"/>\
<reg name=\"psp\" bitsize=\"32\" regnum=\"27\" type=\"int\"/>\
<reg name=\"primask\" bitsize=\"32\" regnum=\"28\" type=\"int\"/></feature>";

/// The security extension part, which holds the banked stack pointers.
const M_SECEXT: &[u8] = b"l<feature name=\"org.gnu.gdb.arm.secext\">\
<reg name=\"msp_ns\" bitsize=\"32\" regnum=\"34\" type=\"int\"/>\
<reg name=\"msp_s\" bitsize=\"32\" regnum=\"35\" type=\"int\"/>\
<reg name=\"psp_ns\" bitsize=\"32\" regnum=\"36\" type=\"int\"/>\
<reg name=\"psp_s\" bitsize=\"32\" regnum=\"37\" type=\"int\"/></feature>";

/// @relation(SPH-DBG-041, scope=function, role=Verifies)
#[test]
fn stack_pointer_numbers_come_from_the_target_description() {
    let mut proxy = proxy();
    let mut memory = memory();
    proxy.observe(
        b"qXfer:features:read:arm-m-system.xml:0,ffb",
        M_SYSTEM_NO_FPU,
    );
    assert_eq!(answer(proxy.handle(b"Hg3", &mut memory)), "OK");
    let sp = hex(&(PSP + 32).to_le_bytes());
    assert_eq!(
        answer(proxy.handle(b"p1a", &mut memory)),
        sp,
        "msp is register 26"
    );
    assert_eq!(
        answer(proxy.handle(b"p1b", &mut memory)),
        sp,
        "psp is register 27"
    );
    assert_eq!(
        answer(proxy.handle(b"p2c", &mut memory)),
        "xxxxxxxx",
        "a core without a floating-point unit has no register 44"
    );
    proxy.observe(b"qXfer:features:read:arm-m-secext.xml:0,ffb", M_SECEXT);
    assert_eq!(
        answer(proxy.handle(b"p23", &mut memory)),
        sp,
        "msp_s is register 35"
    );
    assert_eq!(
        answer(proxy.handle(b"p25", &mut memory)),
        sp,
        "psp_s is register 37"
    );
    assert_eq!(
        answer(proxy.handle(b"p1a", &mut memory)),
        sp,
        "msp stays known"
    );
    proxy.observe(b"qSupported", M_SYSTEM_NO_FPU.strip_prefix(b"l").unwrap());
    proxy.observe(b"qXfer:features:read:target.xml:0,ffb", b"l<target/>");
    assert_eq!(
        answer(proxy.handle(b"p1a", &mut memory)),
        sp,
        "a part without stack pointers keeps the numbers"
    );
}

/// @relation(SPH-DBG-042, scope=function, role=Verifies)
#[test]
fn the_core_thread_and_other_packets_go_to_the_server() {
    let mut proxy = proxy();
    let mut memory = memory();
    assert_eq!(
        proxy.handle(b"g", &mut memory),
        Action::Forward,
        "thread 1 is the core"
    );
    assert_eq!(answer(proxy.handle(b"Hg4", &mut memory)), "OK");
    assert_eq!(
        proxy.handle(b"g", &mut memory),
        Action::Forward,
        "the task that runs on the core has its registers in the core"
    );
    assert_eq!(proxy.handle(b"m20000000,4", &mut memory), Action::Forward);
    assert_eq!(proxy.handle(b"Z1,44020,2", &mut memory), Action::Forward);
    assert_eq!(
        answer(proxy.handle(b"Hc3", &mut memory)),
        "OK",
        "each task resumes with the core"
    );
}

/// @relation(SPH-DBG-041, scope=function, role=Verifies)
#[test]
fn in_a_trap_the_current_task_reads_from_its_saved_context() {
    let mut proxy = proxy();
    let mut memory = memory();
    memory
        .words
        .insert(CURRENT, CONTEXTS + u32::try_from(CONTEXT_BYTES).unwrap());
    assert_eq!(answer(proxy.handle(b"Hg3", &mut memory)), "OK");
    assert_eq!(
        proxy.handle(b"g", &mut memory),
        Action::Forward,
        "in thread mode the current task runs on the core"
    );
    memory.xpsr = 4;
    let words = g_words(&answer(proxy.handle(b"g", &mut memory)));
    assert_eq!(
        words[15], 0x0004_4020,
        "in a trap the trap entry saved the task; its pc comes from its frame, not from the core"
    );
}

/// @relation(SPH-DBG-042, scope=function, role=Verifies)
#[test]
fn the_kernel_state_is_read_only_when_the_core_is_halted() {
    let mut proxy = proxy();
    let mut memory = memory();
    proxy.resumed();
    assert_eq!(proxy.handle(b"qfThreadInfo", &mut memory), Action::Forward);
    assert_eq!(proxy.handle(b"g", &mut memory), Action::Forward);
    assert_eq!(memory.reads, 0, "no read while the core runs");
    proxy.stopped();
    assert_eq!(
        answer(proxy.handle(b"qfThreadInfo", &mut memory)),
        "m1,2,3,4"
    );
}

/// @relation(SPH-DBG-042, scope=function, role=Verifies)
#[test]
fn resume_and_capability_packets_are_rewritten_for_one_core() {
    assert!(resumes(b"c"));
    assert!(resumes(b"vCont;s:3"));
    assert!(!resumes(b"vCont?"));
    assert!(!resumes(b"qC"));
    assert_eq!(rewrite_request(b"vCont;s:3;c"), b"vCont;s;c");
    assert_eq!(
        rewrite_request(b"qSupported:multiprocess+;swbreak+;xmlRegisters=arm"),
        b"qSupported:swbreak+;xmlRegisters=arm"
    );
    assert_eq!(
        rewrite_supported_reply(
            b"PacketSize=20020;qXfer:features:read+;QStartNoAckMode+;multiprocess+"
        ),
        b"PacketSize=20020;qXfer:features:read+"
    );
}

/// @relation(SPH-DBG-040, scope=function, role=Verifies)
#[test]
fn packets_are_framed_and_read_back() {
    assert_eq!(frame(b"qC"), b"$qC#b4");
    let mut reader = Reader::default();
    reader.push(b"+$qC#b");
    assert_eq!(reader.next_unit(), None, "an incomplete packet waits");
    reader.push(b"4\x03$g#67");
    assert_eq!(reader.next_unit(), Some(Unit::Packet(b"qC".to_vec())));
    assert_eq!(reader.next_unit(), Some(Unit::Interrupt));
    assert_eq!(reader.next_unit(), Some(Unit::Packet(b"g".to_vec())));
    assert_eq!(reader.next_unit(), None);
}
