// @relation(SPH-SHIM-015, SPH-KRN-083, SPH-KRN-085, SPH-PORT-080, SPH-SHIM-060, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the system call words.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_task::{
    DecodedCall, DeviceId, FAULT_PART_TASKS, FAULT_PARTS, FaultKind, FaultRecord, MAX_PAYLOAD,
    MAX_TASKS, Request, Span, StepResult, Syscall, SyscallReturn, TaskId, TaskIndex, TaskStatus,
    decode_call, decode_return, encode_call, encode_return,
};

const OUT: Span = Span {
    addr: 0x2000_0100,
    len: 3,
};
const IN: Span = Span {
    addr: 0x2000_0200,
    len: MAX_PAYLOAD as u16,
};

fn round_trip(call: Syscall, outbox: Span, inbox: Span) -> DecodedCall {
    decode_call(&encode_call(call, outbox, inbox)).expect("an encoded call decodes")
}

/// @relation(SPH-SHIM-015, scope=function, role=Verifies)
#[test]
fn each_call_survives_the_words() {
    let peer = TaskIndex(4);
    let calls = [
        Syscall::Post {
            to: peer,
            bits: 0xF0,
        },
        Syscall::SetTimer {
            deadline_us: 0x1_2345_6789,
            bits: 2,
        },
        Syscall::ClearTimer,
        Syscall::Now,
        Syscall::UnmaskIrq { irq: 17 },
        Syscall::Panic,
        Syscall::Restart { task: peer },
        Syscall::Faults { part: 0 },
        Syscall::Faults { part: u8::MAX },
        Syscall::ReportFault { task: peer },
        Syscall::TaskState { task: peer },
    ];
    for call in calls {
        let decoded = round_trip(call, Span::EMPTY, Span::EMPTY);
        assert_eq!(decoded.call, call);
        assert_eq!(decoded.outbox, Span::EMPTY);
        assert_eq!(decoded.inbox, Span::EMPTY);
    }
}

/// @relation(SPH-SHIM-015, SPH-KRN-040, scope=function, role=Verifies)
#[test]
fn send_lengths_are_the_buffer_lengths() {
    let call = Syscall::Send {
        to: TaskIndex(1),
        op: 9,
        len: 0,
        reply_capacity: 0,
    };
    let decoded = round_trip(call, OUT, IN);
    assert_eq!(
        decoded.call,
        Syscall::Send {
            to: TaskIndex(1),
            op: 9,
            len: 3,
            reply_capacity: MAX_PAYLOAD as u16,
        }
    );
    assert_eq!((decoded.outbox, decoded.inbox), (OUT, IN));
}

/// @relation(SPH-SHIM-015, SPH-KRN-041, scope=function, role=Verifies)
#[test]
fn reply_length_is_the_outbox_length() {
    let to = TaskId {
        index: TaskIndex(2),
        generation: 7,
    };
    let decoded = round_trip(
        Syscall::Reply {
            to,
            code: 5,
            len: 0,
        },
        OUT,
        Span::EMPTY,
    );
    assert_eq!(
        decoded.call,
        Syscall::Reply {
            to,
            code: 5,
            len: 3
        }
    );
    assert_eq!(decoded.outbox, OUT);
}

/// @relation(SPH-SHIM-015, SPH-KRN-024, scope=function, role=Verifies)
#[test]
fn receive_that_accepts_requests_needs_a_full_inbox() {
    let accepting = Syscall::Recv {
        mask: 1,
        accept_requests: true,
    };
    assert_eq!(round_trip(accepting, Span::EMPTY, IN).inbox, IN);
    let short = Span {
        addr: IN.addr,
        len: 4,
    };
    assert_eq!(
        decode_call(&encode_call(accepting, Span::EMPTY, short)),
        None
    );
    let notifications_only = Syscall::Recv {
        mask: 1,
        accept_requests: false,
    };
    assert_eq!(
        round_trip(notifications_only, Span::EMPTY, Span::EMPTY).call,
        notifications_only
    );
}

/// @relation(SPH-SHIM-015, SPH-KRN-070, scope=function, role=Verifies)
#[test]
fn malformed_words_do_not_decode() {
    assert_eq!(
        decode_call(&[15, 0, 0, 0, 0, 0, 0, 0]),
        None,
        "unknown kind"
    );
    assert_eq!(
        decode_return(&[8, 2, 0, 0, 0, 0, 0, 0]),
        None,
        "stopped flag other than 0 or 1"
    );
    assert_eq!(
        decode_return(&[8, 0, 0x1_0000, 0, 0, 0, 0, 0]),
        None,
        "generation above 65 535"
    );
    assert_eq!(
        decode_call(&[1, 256, 0, 0, 0, 0, 0, 0]),
        None,
        "task index above 255"
    );
    assert_eq!(
        decode_call(&[2, 1, 0x1_0000, 0, 0, 0, 0, 0]),
        None,
        "operation above 65 535"
    );
    assert_eq!(
        decode_call(&[2, 1, 0, 0, 0x1_0000, 0, 0, 0]),
        None,
        "length above 65 535"
    );
    assert_eq!(
        decode_call(&[0, 1, 2, 0, 0, 0, 0, 0]),
        None,
        "accept flag other than 0 or 1"
    );
    assert_eq!(
        decode_call(&[7, 300, 0, 0, 0, 0, 0, 0]),
        None,
        "interrupt above 255"
    );
}

/// @relation(SPH-SHIM-015, scope=function, role=Verifies)
#[test]
fn each_result_survives_the_words() {
    let mut record = FaultRecord::CLEAR;
    record.faults[0] = Some(FaultKind::MemoryAccess);
    record.faults[9] = Some(FaultKind::SyscallViolation);
    record.faults[MAX_TASKS - 1] = Some(FaultKind::BudgetOverrun);
    record.faults[17] = Some(FaultKind::Reported);
    let results = [
        SyscallReturn::Done,
        SyscallReturn::Notified(0x8000_0001),
        SyscallReturn::Request(Request {
            sender: TaskId {
                index: TaskIndex(3),
                generation: 65_535,
            },
            op: 12,
            len: 128,
        }),
        SyscallReturn::Reply { code: 4, len: 2 },
        SyscallReturn::ReceiverFailed,
        SyscallReturn::ReplyDiscarded,
        SyscallReturn::Now(u64::MAX - 1),
        SyscallReturn::Faults(record.part(0)),
        SyscallReturn::Faults(record.part(FAULT_PARTS - 1)),
        SyscallReturn::Faults(FaultRecord::CLEAR.part(0)),
        SyscallReturn::TaskState(TaskStatus {
            stopped: true,
            generation: 65_535,
        }),
        SyscallReturn::TaskState(TaskStatus {
            stopped: false,
            generation: 0,
        }),
    ];
    for result in results {
        assert_eq!(decode_return(&encode_return(&result)), Some(result));
    }
}

const ID_96: [u32; 4] = [0x0012_0034, 0x3456_7801, 0x4142_4344, 0];

/// @relation(SPH-SHIM-015, SPH-KRN-083, scope=function, role=Verifies)
#[test]
fn device_id_call_and_result_survive_the_words() {
    let decoded = round_trip(Syscall::DeviceId, Span::EMPTY, Span::EMPTY);
    assert_eq!(decoded.call, Syscall::DeviceId);
    assert_eq!((decoded.outbox, decoded.inbox), (Span::EMPTY, Span::EMPTY));
    let ids = [
        (ID_96, 96),
        ([0x5A5A_0001, 0x0000_ABCD, 0, 0], 64),
        ([0b10, 0, 0, 0], 2),
        ([u32::MAX, u32::MAX, u32::MAX, 0x7FFF_FFFF], 128),
    ];
    let none = SyscallReturn::DeviceId(None);
    assert_eq!(decode_return(&encode_return(&none)), Some(none));
    for (words, bits) in ids {
        let id = DeviceId::new(words, bits).expect("a valid ID");
        let result = SyscallReturn::DeviceId(Some(id));
        assert_eq!(decode_return(&encode_return(&result)), Some(result));
    }
}

/// The result words of a device ID: tag 9, the length in bits in word 1 (0 for none), and the ID in
/// words 2 to 5, bit 0 of the ID in bit 0 of word 2. The call is kind 13.
/// @relation(SPH-SHIM-015, SPH-KRN-083, scope=function, role=Verifies)
#[test]
fn device_id_words_hold_the_length_and_the_id() {
    let id = DeviceId::new(ID_96, 96).expect("a 96-bit ID");
    assert_eq!(
        encode_return(&SyscallReturn::DeviceId(Some(id))),
        [9, 96, ID_96[0], ID_96[1], ID_96[2], 0, 0, 0]
    );
    assert_eq!(
        encode_return(&SyscallReturn::DeviceId(None)),
        [9, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(
        encode_call(Syscall::DeviceId, Span::EMPTY, Span::EMPTY),
        [13, 0, 0, 0, 0, 0, 0, 0]
    );
}

/// @relation(SPH-SHIM-015, SPH-KRN-085, SPH-PORT-080, scope=function, role=Verifies)
#[test]
fn malformed_device_id_words_do_not_decode() {
    let malformed = [
        ([9, 129, 1, 0, 0, 0, 0, 0], "length above 128 bits"),
        ([9, 0, 1, 0, 0, 0, 0, 0], "none with a set bit"),
        ([9, 8, 0x100, 0, 0, 0, 0, 0], "a set bit above the length"),
        ([9, 64, 0, 0, 0, 0, 0, 0], "an erased ID of zeros"),
        (
            [9, 64, u32::MAX, u32::MAX, 0, 0, 0, 0],
            "an erased ID of ones",
        ),
        ([9, 32, 7, 0, 0, 0, 1, 0], "a set word after the ID"),
    ];
    for (words, reason) in malformed {
        assert_eq!(decode_return(&words), None, "{reason}");
    }
}

/// @relation(SPH-KRN-085, SPH-PORT-080, scope=function, role=Verifies)
#[test]
fn device_id_refuses_a_value_that_is_no_id() {
    let refused = [
        ([1, 0, 0, 0], 0, "no bits"),
        ([1, 0, 0, 0], 129, "more than 128 bits"),
        ([0x1_0000, 0, 0, 0], 16, "a bit above the length"),
        ([0, 1, 0, 0], 32, "a bit in a word above the length"),
        ([0, 0, 0, 0], 64, "each bit 0"),
        ([u32::MAX, u32::MAX, 0, 0], 64, "each bit 1"),
        ([0xFFFF, 0, 0, 0], 16, "each bit 1 of 16 bits"),
        ([u32::MAX; 4], 128, "each bit 1 of 128 bits"),
    ];
    for (words, bits, reason) in refused {
        assert_eq!(DeviceId::new(words, bits), None, "{reason}");
    }
    let id = DeviceId::new([0xFFFE, 0, 0, 0], 16).expect("one bit 0 makes an ID");
    assert_eq!((id.words(), id.bits()), ([0xFFFE, 0, 0, 0], 16));
    let wide = DeviceId::new([0, 0, 0, 0x8000_0000], 128).expect("one bit 1 makes an ID");
    assert_eq!(wide.bits(), 128);
}

/// @relation(SPH-SHIM-015, SPH-SHIM-060, scope=function, role=Verifies)
#[test]
fn the_self_test_call_and_its_results_survive_the_words() {
    let decoded = round_trip(Syscall::SelfTest, Span::EMPTY, Span::EMPTY);
    assert_eq!(decoded.call, Syscall::SelfTest);
    assert_eq!((decoded.outbox, decoded.inbox), (Span::EMPTY, Span::EMPTY));
    assert_eq!(
        encode_call(Syscall::SelfTest, Span::EMPTY, Span::EMPTY)[0],
        14
    );
    for result in [
        SyscallReturn::SelfTest(StepResult {
            step: 0,
            passed: true,
        }),
        SyscallReturn::SelfTest(StepResult {
            step: 255,
            passed: false,
        }),
        SyscallReturn::SelfTestGranted,
    ] {
        assert_eq!(decode_return(&encode_return(&result)), Some(result));
    }
    let words = encode_return(&SyscallReturn::SelfTest(StepResult {
        step: 3,
        passed: true,
    }));
    assert_eq!(words, [10, 3, 1, 0, 0, 0, 0, 0]);
    let mut bad = words;
    bad[2] = 2;
    assert_eq!(decode_return(&bad), None, "pass is 0 or 1");
    bad = words;
    bad[1] = 256;
    assert_eq!(decode_return(&bad), None, "the step index is a byte");
}

/// The parts of a fault record, read one by one, give the whole record at each task capacity
/// (SPH-KRN-064, SPH-KRN-087).
/// @relation(SPH-KRN-064, SPH-KRN-087, scope=function, role=Verifies)
#[test]
fn the_parts_of_a_fault_record_give_the_whole_record() {
    let mut record = FaultRecord::CLEAR;
    for (index, fault) in record.faults.iter_mut().enumerate() {
        if index % 3 == 0 {
            *fault = Some(FaultKind::Panic);
        }
    }
    record.faults[MAX_TASKS - 1] = Some(FaultKind::Reported);
    let mut read = FaultRecord::CLEAR;
    for part in 0..FAULT_PARTS {
        let words = encode_return(&SyscallReturn::Faults(record.part(part)));
        let Some(SyscallReturn::Faults(decoded)) = decode_return(&words) else {
            panic!("part {part} of the fault record decodes");
        };
        read.apply(part, &decoded);
    }
    assert_eq!(read, record);
    assert_eq!(usize::from(FAULT_PARTS) * FAULT_PART_TASKS, MAX_TASKS);
}

/// Each word after the words that a result kind uses is zero, also when each used word holds its
/// largest value.
/// @relation(SPH-SHIM-080, scope=function, role=Verifies)
#[test]
fn the_unused_words_of_each_result_are_zero() {
    let mut record = FaultRecord::CLEAR;
    for fault in &mut record.faults {
        *fault = Some(FaultKind::Reported);
    }
    let id = DeviceId::new(ID_96, 96).expect("a 96-bit ID");
    let results = [
        (SyscallReturn::Done, 1),
        (SyscallReturn::Notified(u32::MAX), 2),
        (
            SyscallReturn::Request(Request {
                sender: TaskId {
                    index: TaskIndex(u8::MAX),
                    generation: u16::MAX,
                },
                op: u16::MAX,
                len: u16::MAX,
            }),
            5,
        ),
        (
            SyscallReturn::Reply {
                code: u16::MAX,
                len: u16::MAX,
            },
            3,
        ),
        (SyscallReturn::ReceiverFailed, 1),
        (SyscallReturn::ReplyDiscarded, 1),
        (SyscallReturn::Now(u64::MAX), 3),
        (SyscallReturn::Faults(record.part(0)), 5),
        (
            SyscallReturn::TaskState(TaskStatus {
                stopped: true,
                generation: u16::MAX,
            }),
            3,
        ),
        (SyscallReturn::DeviceId(None), 2),
        (SyscallReturn::DeviceId(Some(id)), 6),
        (
            SyscallReturn::SelfTest(StepResult {
                step: u8::MAX,
                passed: true,
            }),
            3,
        ),
        (SyscallReturn::SelfTestGranted, 1),
    ];
    for (result, used) in results {
        let words = encode_return(&result);
        assert_eq!(
            words[used..],
            [0u32; 8][used..],
            "{result:?} leaves a value in an unused word"
        );
    }
}
