// @relation(SPH-SHIM-015, SPH-SHIM-010, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the system call words (HA-PANIC-EVIDENCE). A task controls each call word,
//! so the decode must be total and must agree with the encode.

use super::{DecodedCall, Span, decode_call, decode_return, encode_call, encode_return};
use crate::abi::{MAX_PAYLOAD, Syscall, SyscallReturn};

/// For every 8 call words, `decode_call` gives a result and does not panic. A send or a reply that
/// decodes has the lengths of its buffers, so the call and its buffers cannot disagree. A receive
/// that accepts requests has an inbox of at least `MAX_PAYLOAD` bytes (SPH-SHIM-015).
/// @relation(SPH-SHIM-015, SPH-SHIM-010, scope=function, role=Verifies)
#[kani::proof]
fn decode_call_is_total() {
    let words: [u32; 8] = kani::any();
    let Some(decoded) = decode_call(&words) else {
        return;
    };
    kani::cover!(true, "a call decodes");
    if let Syscall::Send {
        len,
        reply_capacity,
        ..
    } = decoded.call
    {
        assert_eq!(len, decoded.outbox.len);
        assert_eq!(reply_capacity, decoded.inbox.len);
    }
    if let Syscall::Reply { len, .. } = decoded.call {
        assert_eq!(len, decoded.outbox.len);
        assert_eq!(decoded.inbox, Span::EMPTY);
    }
    if let Syscall::Recv {
        accept_requests: true,
        ..
    } = decoded.call
    {
        assert!(usize::from(decoded.inbox.len) >= MAX_PAYLOAD);
    }
}

/// For every 8 result words, `decode_return` gives a result and does not panic. The unwind bound
/// of 33 covers the loop over the 32 tasks of a fault record.
/// @relation(SPH-SHIM-015, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(33)]
fn decode_return_is_total() {
    let words: [u32; 8] = kani::any();
    let decoded = decode_return(&words);
    kani::cover!(decoded.is_some(), "a result decodes");
}

/// Tells whether a call and its buffers are the ones that `decode_call` gives: the lengths of a send
/// and a reply are the buffer lengths, and a buffer that the call does not use is empty.
fn consistent(call: Syscall, outbox: Span, inbox: Span) -> bool {
    if let Syscall::Recv { .. } = call {
        return outbox == Span::EMPTY;
    }
    if let Syscall::Send {
        len,
        reply_capacity,
        ..
    } = call
    {
        return len == outbox.len && reply_capacity == inbox.len;
    }
    if let Syscall::Reply { len, .. } = call {
        return len == outbox.len && inbox == Span::EMPTY;
    }
    outbox == Span::EMPTY && inbox == Span::EMPTY
}

/// For every call and buffers that agree with each other, the decode of the encode gives the same
/// call and buffers. The one exception is a receive that accepts requests with an inbox of fewer
/// than `MAX_PAYLOAD` bytes: the decode refuses it (SPH-SHIM-015).
/// @relation(SPH-SHIM-015, scope=function, role=Verifies)
#[kani::proof]
fn call_round_trips() {
    let call: Syscall = kani::any();
    let outbox: Span = kani::any();
    let inbox: Span = kani::any();
    kani::assume(consistent(call, outbox, inbox));
    let decoded = decode_call(&encode_call(call, outbox, inbox));
    if let Syscall::Recv {
        accept_requests: true,
        ..
    } = call
    {
        if usize::from(inbox.len) < MAX_PAYLOAD {
            assert!(decoded.is_none());
            return;
        }
    }
    let expected = DecodedCall {
        call,
        outbox,
        inbox,
    };
    assert_eq!(decoded, Some(expected));
}

/// For every 8 call words that decode, the encode of the decoded call decodes to the same call: the
/// decode keeps no information that the encode loses.
/// @relation(SPH-SHIM-015, scope=function, role=Verifies)
#[kani::proof]
fn decoded_call_round_trips() {
    let words: [u32; 8] = kani::any();
    let Some(decoded) = decode_call(&words) else {
        return;
    };
    let again = decode_call(&encode_call(decoded.call, decoded.outbox, decoded.inbox));
    assert_eq!(again, Some(decoded));
}

/// For every system call result, the decode of the encode gives the same result.
/// @relation(SPH-SHIM-015, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(33)]
fn return_round_trips() {
    let result: SyscallReturn = kani::any();
    let decoded = decode_return(&encode_return(&result));
    assert_eq!(decoded, Some(result));
}
