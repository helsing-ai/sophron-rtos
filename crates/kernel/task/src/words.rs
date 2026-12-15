// @relation(SPH-SHIM-015, SPH-KRN-083, SPH-SHIM-060, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The system call as 32-bit words, for a target port (SPH-SHIM-015).
//!
//! A task gives a call as [`CallWords`] and receives the result as [`ReturnWords`]. Word 0 holds
//! the kind. The other words depend on the kind:
//!
//! | Kind | Call | Word 1 | Word 2 | Word 3 | Word 4 | Word 5 | Word 6 | Word 7 |
//! | --- | --- | --- | --- | --- | --- | --- | --- | --- |
//! | 0 | Recv | mask | accept requests: 0 or 1 | | | inbox address | inbox length | |
//! | 1 | Post | to | bits | | | | | |
//! | 2 | Send | to | operation | outbox address | outbox length | inbox address | inbox length | |
//! | 3 | Reply | to index | to generation | outbox address | outbox length | | | code |
//! | 4 | SetTimer | deadline, low word | deadline, high word | | | | | bits |
//! | 5 | ClearTimer | | | | | | | |
//! | 6 | Now | | | | | | | |
//! | 7 | UnmaskIrq | interrupt | | | | | | |
//! | 8 | Panic | | | | | | | |
//! | 9 | Restart | task | | | | | | |
//! | 10 | Faults | part | | | | | | |
//! | 11 | ReportFault | task | | | | | | |
//! | 12 | TaskState | task | | | | | | |
//! | 13 | DeviceId | | | | | | | |
//! | 14 | SelfTest | | | | | | | |
//!
//! The result of a fault query has tag 7: words 1 to 4 hold the fault kind of each of the 32 tasks
//! of the part that the call names, four bits for each task, task 0 of the part in bits 0 to 3 of
//! word 1 (SPH-KRN-064).
//!
//! The result of a task state query has tag 8: word 1 is 1 for a stopped task, else 0, and word 2 is
//! the generation.
//!
//! The result of a device ID call has tag 9: word 1 is the length of the ID in bits, or 0 when the
//! device has no ID, and words 2 to 5 hold the ID, with bit 0 of the ID in bit 0 of word 2
//! (SPH-KRN-083). Each bit above the length is 0.
//!
//! The result of a self-test call has tag 10: word 1 is the index of the step, and word 2 is 1 for a
//! pass, else 0 (SPH-SHIM-060). Tag 11 is the grant that the kernel core gives to the shim core,
//! which the shim core replaces with the result of the step before the task runs.
//!
//! The length of a send payload and the reply capacity of a send are the outbox and inbox lengths,
//! so the call and its buffers cannot disagree.

use crate::abi::{
    DeviceId, FAULT_PART_TASKS, FaultKind, FaultPart, MAX_PAYLOAD, Request, StepResult, Syscall,
    SyscallReturn, TaskId, TaskIndex, TaskStatus,
};

/// The words of a system call.
pub type CallWords = [u32; 8];

/// The words of a system call result.
pub type ReturnWords = [u32; 8];

/// A buffer of task memory: a 32-bit address and a length in bytes.
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    /// The address of the first byte.
    pub addr: u32,
    /// The number of bytes.
    pub len: u16,
}

impl Span {
    /// A buffer of no bytes.
    pub const EMPTY: Span = Span { addr: 0, len: 0 };
}

/// A system call with its outbox and inbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodedCall {
    /// The call.
    pub call: Syscall,
    /// The bytes that the call sends.
    pub outbox: Span,
    /// The buffer that receives bytes for the task.
    pub inbox: Span,
}

const KIND_RECV: u32 = 0;
const KIND_POST: u32 = 1;
const KIND_SEND: u32 = 2;
const KIND_REPLY: u32 = 3;
const KIND_SET_TIMER: u32 = 4;
const KIND_CLEAR_TIMER: u32 = 5;
const KIND_NOW: u32 = 6;
const KIND_UNMASK_IRQ: u32 = 7;
const KIND_PANIC: u32 = 8;
const KIND_RESTART: u32 = 9;
const KIND_FAULTS: u32 = 10;
const KIND_REPORT_FAULT: u32 = 11;
const KIND_TASK_STATE: u32 = 12;
const KIND_DEVICE_ID: u32 = 13;
const KIND_SELF_TEST: u32 = 14;

const RETURN_DONE: u32 = 0;
const RETURN_NOTIFIED: u32 = 1;
const RETURN_REQUEST: u32 = 2;
const RETURN_REPLY: u32 = 3;
const RETURN_RECEIVER_FAILED: u32 = 4;
const RETURN_REPLY_DISCARDED: u32 = 5;
const RETURN_NOW: u32 = 6;
const RETURN_FAULTS: u32 = 7;
const RETURN_TASK_STATE: u32 = 8;
const RETURN_DEVICE_ID: u32 = 9;
const RETURN_SELF_TEST: u32 = 10;
const RETURN_SELF_TEST_GRANTED: u32 = 11;

/// The number of fault kinds that one result word holds: four bits for each task.
const KINDS_PER_WORD: usize = 8;

fn word(words: &[u32; 8], index: usize) -> u32 {
    words.get(index).copied().unwrap_or(0)
}

fn field8(value: u32) -> Option<u8> {
    let Ok(narrow) = u8::try_from(value) else {
        return None;
    };
    Some(narrow)
}

fn field16(value: u32) -> Option<u16> {
    let Ok(narrow) = u16::try_from(value) else {
        return None;
    };
    Some(narrow)
}

fn span(words: &[u32; 8], addr: usize, len: usize) -> Option<Span> {
    let Some(len) = field16(word(words, len)) else {
        return None;
    };
    Some(Span {
        addr: word(words, addr),
        len,
    })
}

fn split(value: u64) -> (u32, u32) {
    let low = u32::try_from(value & u64::from(u32::MAX)).unwrap_or(0);
    let high = u32::try_from(value >> 32).unwrap_or(0);
    (low, high)
}

fn join(low: u32, high: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

/// Decodes call words. Gives `None` when the words are not a system call (SPH-SHIM-015).
pub fn decode_call(words: &CallWords) -> Option<DecodedCall> {
    let kind = word(words, 0);
    if kind <= KIND_REPLY {
        return decode_ipc(words, kind);
    }
    let Some(call) = decode_control(words, kind) else {
        return None;
    };
    Some(DecodedCall {
        call,
        outbox: Span::EMPTY,
        inbox: Span::EMPTY,
    })
}

fn decode_ipc(words: &CallWords, kind: u32) -> Option<DecodedCall> {
    if kind == KIND_RECV {
        return decode_recv(words);
    }
    if kind == KIND_POST {
        let Some(to) = field8(word(words, 1)) else {
            return None;
        };
        let call = Syscall::Post {
            to: TaskIndex(to),
            bits: word(words, 2),
        };
        return Some(DecodedCall {
            call,
            outbox: Span::EMPTY,
            inbox: Span::EMPTY,
        });
    }
    if kind == KIND_SEND {
        return decode_send(words);
    }
    decode_reply(words)
}

fn decode_recv(words: &CallWords) -> Option<DecodedCall> {
    let accept = word(words, 2);
    let Some(inbox) = span(words, 5, 6) else {
        return None;
    };
    let accept_requests = accept == 1;
    let valid_flag = accept <= 1;
    let inbox_holds_a_request = usize::from(inbox.len) >= MAX_PAYLOAD;
    let valid = valid_flag && (inbox_holds_a_request || !accept_requests);
    if !valid {
        return None;
    }
    let call = Syscall::Recv {
        mask: word(words, 1),
        accept_requests,
    };
    Some(DecodedCall {
        call,
        outbox: Span::EMPTY,
        inbox,
    })
}

fn decode_send(words: &CallWords) -> Option<DecodedCall> {
    let (Some(to), Some(op), Some(outbox), Some(inbox)) = (
        field8(word(words, 1)),
        field16(word(words, 2)),
        span(words, 3, 4),
        span(words, 5, 6),
    ) else {
        return None;
    };
    let call = Syscall::Send {
        to: TaskIndex(to),
        op,
        len: outbox.len,
        reply_capacity: inbox.len,
    };
    Some(DecodedCall {
        call,
        outbox,
        inbox,
    })
}

fn decode_reply(words: &CallWords) -> Option<DecodedCall> {
    let (Some(index), Some(generation), Some(outbox), Some(code)) = (
        field8(word(words, 1)),
        field16(word(words, 2)),
        span(words, 3, 4),
        field16(word(words, 7)),
    ) else {
        return None;
    };
    let call = Syscall::Reply {
        to: TaskId {
            index: TaskIndex(index),
            generation,
        },
        code,
        len: outbox.len,
    };
    Some(DecodedCall {
        call,
        outbox,
        inbox: Span::EMPTY,
    })
}

fn decode_control(words: &CallWords, kind: u32) -> Option<Syscall> {
    if kind == KIND_SET_TIMER {
        return Some(Syscall::SetTimer {
            deadline_us: join(word(words, 1), word(words, 2)),
            bits: word(words, 7),
        });
    }
    if kind == KIND_CLEAR_TIMER {
        return Some(Syscall::ClearTimer);
    }
    if kind == KIND_NOW {
        return Some(Syscall::Now);
    }
    if kind == KIND_PANIC {
        return Some(Syscall::Panic);
    }
    if kind == KIND_FAULTS {
        let Some(part) = field8(word(words, 1)) else {
            return None;
        };
        return Some(Syscall::Faults { part });
    }
    if kind == KIND_DEVICE_ID {
        return Some(Syscall::DeviceId);
    }
    if kind == KIND_SELF_TEST {
        return Some(Syscall::SelfTest);
    }
    decode_indexed(words, kind)
}

fn decode_indexed(words: &CallWords, kind: u32) -> Option<Syscall> {
    let Some(value) = field8(word(words, 1)) else {
        return None;
    };
    if kind == KIND_UNMASK_IRQ {
        return Some(Syscall::UnmaskIrq { irq: value });
    }
    if kind == KIND_RESTART {
        return Some(Syscall::Restart {
            task: TaskIndex(value),
        });
    }
    if kind == KIND_REPORT_FAULT {
        return Some(Syscall::ReportFault {
            task: TaskIndex(value),
        });
    }
    if kind == KIND_TASK_STATE {
        return Some(Syscall::TaskState {
            task: TaskIndex(value),
        });
    }
    None
}

/// Encodes a system call with its buffers. For a send and a reply, the payload length and the
/// reply capacity are the buffer lengths; the length fields of `call` are not encoded.
pub fn encode_call(call: Syscall, outbox: Span, inbox: Span) -> CallWords {
    let (out_addr, out_len) = (outbox.addr, u32::from(outbox.len));
    let (in_addr, in_len) = (inbox.addr, u32::from(inbox.len));
    if let Syscall::Recv {
        mask,
        accept_requests,
    } = call
    {
        let accept = u32::from(accept_requests);
        return [KIND_RECV, mask, accept, 0, 0, in_addr, in_len, 0];
    }
    if let Syscall::Post { to, bits } = call {
        return [KIND_POST, u32::from(to.0), bits, 0, 0, 0, 0, 0];
    }
    if let Syscall::Send { to, op, .. } = call {
        let (to, op) = (u32::from(to.0), u32::from(op));
        return [KIND_SEND, to, op, out_addr, out_len, in_addr, in_len, 0];
    }
    if let Syscall::Reply { to, code, .. } = call {
        let (index, generation) = (u32::from(to.index.0), u32::from(to.generation));
        let code = u32::from(code);
        return [KIND_REPLY, index, generation, out_addr, out_len, 0, 0, code];
    }
    encode_control(call)
}

fn encode_control(call: Syscall) -> CallWords {
    if let Syscall::SetTimer { deadline_us, bits } = call {
        let (low, high) = split(deadline_us);
        return [KIND_SET_TIMER, low, high, 0, 0, 0, 0, bits];
    }
    if let Syscall::UnmaskIrq { irq } = call {
        return [KIND_UNMASK_IRQ, u32::from(irq), 0, 0, 0, 0, 0, 0];
    }
    if let Syscall::Restart { task } = call {
        return [KIND_RESTART, u32::from(task.0), 0, 0, 0, 0, 0, 0];
    }
    if let Syscall::ReportFault { task } = call {
        return [KIND_REPORT_FAULT, u32::from(task.0), 0, 0, 0, 0, 0, 0];
    }
    if let Syscall::TaskState { task } = call {
        return [KIND_TASK_STATE, u32::from(task.0), 0, 0, 0, 0, 0, 0];
    }
    if let Syscall::ClearTimer = call {
        return [KIND_CLEAR_TIMER, 0, 0, 0, 0, 0, 0, 0];
    }
    if let Syscall::Now = call {
        return [KIND_NOW, 0, 0, 0, 0, 0, 0, 0];
    }
    if let Syscall::Faults { part } = call {
        return [KIND_FAULTS, u32::from(part), 0, 0, 0, 0, 0, 0];
    }
    if let Syscall::DeviceId = call {
        return [KIND_DEVICE_ID, 0, 0, 0, 0, 0, 0, 0];
    }
    if let Syscall::SelfTest = call {
        return [KIND_SELF_TEST, 0, 0, 0, 0, 0, 0, 0];
    }
    [KIND_PANIC, 0, 0, 0, 0, 0, 0, 0]
}

/// Encodes a system call result, with zero in each word that the kind does not use.
///
/// @relation(SPH-SHIM-080, scope=function)
pub fn encode_return(result: &SyscallReturn) -> ReturnWords {
    if let SyscallReturn::Notified(bits) = *result {
        return [RETURN_NOTIFIED, bits, 0, 0, 0, 0, 0, 0];
    }
    if let SyscallReturn::Request(request) = *result {
        return [
            RETURN_REQUEST,
            u32::from(request.sender.index.0),
            u32::from(request.sender.generation),
            u32::from(request.op),
            u32::from(request.len),
            0,
            0,
            0,
        ];
    }
    if let SyscallReturn::Reply { code, len } = *result {
        return [RETURN_REPLY, u32::from(code), u32::from(len), 0, 0, 0, 0, 0];
    }
    if let SyscallReturn::Now(time_us) = *result {
        let (low, high) = split(time_us);
        return [RETURN_NOW, low, high, 0, 0, 0, 0, 0];
    }
    if let SyscallReturn::Faults(part) = *result {
        return encode_faults(&part);
    }
    if let SyscallReturn::TaskState(status) = *result {
        let stopped = u32::from(status.stopped);
        let generation = u32::from(status.generation);
        return [RETURN_TASK_STATE, stopped, generation, 0, 0, 0, 0, 0];
    }
    if let SyscallReturn::DeviceId(id) = *result {
        return encode_device_id(id);
    }
    if let SyscallReturn::SelfTest(step) = *result {
        let (index, passed) = (u32::from(step.step), u32::from(step.passed));
        return [RETURN_SELF_TEST, index, passed, 0, 0, 0, 0, 0];
    }
    encode_plain(result)
}

fn encode_device_id(id: Option<DeviceId>) -> ReturnWords {
    let Some(id) = id else {
        return [RETURN_DEVICE_ID, 0, 0, 0, 0, 0, 0, 0];
    };
    let [w0, w1, w2, w3] = id.words();
    [RETURN_DEVICE_ID, u32::from(id.bits()), w0, w1, w2, w3, 0, 0]
}

fn decode_device_id(words: &ReturnWords) -> Option<SyscallReturn> {
    let [_, bits, w0, w1, w2, w3, w6, w7] = *words;
    let id_words = [w0, w1, w2, w3];
    if w6 != 0 || w7 != 0 {
        return None;
    }
    if bits == 0 {
        if id_words != [0; 4] {
            return None;
        }
        return Some(SyscallReturn::DeviceId(None));
    }
    let Some(bits) = field8(bits) else {
        return None;
    };
    let Some(id) = DeviceId::new(id_words, bits) else {
        return None;
    };
    Some(SyscallReturn::DeviceId(Some(id)))
}

fn encode_plain(result: &SyscallReturn) -> ReturnWords {
    if let SyscallReturn::ReceiverFailed = *result {
        return [RETURN_RECEIVER_FAILED, 0, 0, 0, 0, 0, 0, 0];
    }
    if let SyscallReturn::ReplyDiscarded = *result {
        return [RETURN_REPLY_DISCARDED, 0, 0, 0, 0, 0, 0, 0];
    }
    if let SyscallReturn::SelfTestGranted = *result {
        return [RETURN_SELF_TEST_GRANTED, 0, 0, 0, 0, 0, 0, 0];
    }
    [RETURN_DONE, 0, 0, 0, 0, 0, 0, 0]
}

fn kind_code(kind: Option<FaultKind>) -> u32 {
    let Some(kind) = kind else {
        return 0;
    };
    if kind == FaultKind::MemoryAccess {
        return 1;
    }
    if kind == FaultKind::IllegalInstruction {
        return 2;
    }
    if kind == FaultKind::Panic {
        return 3;
    }
    if kind == FaultKind::BudgetOverrun {
        return 4;
    }
    if kind == FaultKind::SyscallViolation {
        return 5;
    }
    6
}

fn kind_of(code: u32) -> Option<Option<FaultKind>> {
    let kinds = [
        None,
        Some(FaultKind::MemoryAccess),
        Some(FaultKind::IllegalInstruction),
        Some(FaultKind::Panic),
        Some(FaultKind::BudgetOverrun),
        Some(FaultKind::SyscallViolation),
        Some(FaultKind::Reported),
    ];
    let Ok(index) = usize::try_from(code) else {
        return None;
    };
    kinds.get(index).copied()
}

fn encode_faults(part: &FaultPart) -> ReturnWords {
    let mut words = [RETURN_FAULTS, 0, 0, 0, 0, 0, 0, 0];
    for (task, fault) in part.kinds.iter().enumerate() {
        let slot = task
            .checked_div(KINDS_PER_WORD)
            .unwrap_or(0)
            .saturating_add(1);
        let nibble = task
            .checked_rem(KINDS_PER_WORD)
            .unwrap_or(0)
            .saturating_mul(4);
        let shifted = kind_code(*fault)
            .checked_shl(u32::try_from(nibble).unwrap_or(0))
            .unwrap_or(0);
        if let Some(target) = words.get_mut(slot) {
            *target |= shifted;
        }
    }
    words
}

/// Decodes result words. Gives `None` when the words are not a result.
pub fn decode_return(words: &ReturnWords) -> Option<SyscallReturn> {
    let tag = word(words, 0);
    if tag == RETURN_REQUEST {
        return decode_request(words);
    }
    if tag == RETURN_FAULTS {
        return decode_faults(words);
    }
    if tag == RETURN_TASK_STATE {
        return decode_task_state(words);
    }
    if tag == RETURN_DEVICE_ID {
        return decode_device_id(words);
    }
    if tag == RETURN_SELF_TEST {
        return decode_self_test(words);
    }
    decode_simple(words, tag)
}

fn decode_simple(words: &ReturnWords, tag: u32) -> Option<SyscallReturn> {
    if tag == RETURN_DONE {
        return Some(SyscallReturn::Done);
    }
    if tag == RETURN_NOTIFIED {
        return Some(SyscallReturn::Notified(word(words, 1)));
    }
    if tag == RETURN_RECEIVER_FAILED {
        return Some(SyscallReturn::ReceiverFailed);
    }
    if tag == RETURN_REPLY_DISCARDED {
        return Some(SyscallReturn::ReplyDiscarded);
    }
    if tag == RETURN_NOW {
        return Some(SyscallReturn::Now(join(word(words, 1), word(words, 2))));
    }
    if tag == RETURN_SELF_TEST_GRANTED {
        return Some(SyscallReturn::SelfTestGranted);
    }
    if tag != RETURN_REPLY {
        return None;
    }
    let (Some(code), Some(len)) = (field16(word(words, 1)), field16(word(words, 2))) else {
        return None;
    };
    Some(SyscallReturn::Reply { code, len })
}

fn decode_task_state(words: &ReturnWords) -> Option<SyscallReturn> {
    let stopped = word(words, 1);
    let (true, Some(generation)) = (stopped <= 1, field16(word(words, 2))) else {
        return None;
    };
    Some(SyscallReturn::TaskState(TaskStatus {
        stopped: stopped == 1,
        generation,
    }))
}

fn decode_self_test(words: &ReturnWords) -> Option<SyscallReturn> {
    let passed = word(words, 2);
    let (true, Some(step)) = (passed <= 1, field8(word(words, 1))) else {
        return None;
    };
    Some(SyscallReturn::SelfTest(StepResult {
        step,
        passed: passed == 1,
    }))
}

fn decode_request(words: &ReturnWords) -> Option<SyscallReturn> {
    let (Some(index), Some(generation), Some(op), Some(len)) = (
        field8(word(words, 1)),
        field16(word(words, 2)),
        field16(word(words, 3)),
        field16(word(words, 4)),
    ) else {
        return None;
    };
    Some(SyscallReturn::Request(Request {
        sender: TaskId {
            index: TaskIndex(index),
            generation,
        },
        op,
        len,
    }))
}

fn decode_faults(words: &ReturnWords) -> Option<SyscallReturn> {
    let unused = word(words, 5) | word(words, 6) | word(words, 7);
    if unused != 0 {
        return None;
    }
    let mut kinds = [None; FAULT_PART_TASKS];
    for task in 0..FAULT_PART_TASKS {
        let slot = task
            .checked_div(KINDS_PER_WORD)
            .unwrap_or(0)
            .saturating_add(1);
        let nibble = task
            .checked_rem(KINDS_PER_WORD)
            .unwrap_or(0)
            .saturating_mul(4);
        let code = word(words, slot)
            .checked_shr(u32::try_from(nibble).unwrap_or(0))
            .unwrap_or(0)
            & 0xF;
        let Some(kind) = kind_of(code) else {
            return None;
        };
        if let Some(target) = kinds.get_mut(task) {
            *target = kind;
        }
    }
    Some(SyscallReturn::Faults(FaultPart { kinds }))
}

#[cfg(kani)]
mod proofs;
