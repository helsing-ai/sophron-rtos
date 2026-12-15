// @relation(SPH-PORT-003, SPH-PORT-005, SPH-PORT-015, SPH-STK-030, SPH-STK-031, SPH-PORT-079, SPH-STK-034, SPH-SHIM-060, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The task interface trait. Its operations need no exclusive access (SPH-PORT-015): they hold no
//! task state, and each passes its buffers as arguments. The timer of the task is a handle of its
//! own ([`crate::Timer`]).

use crate::abi::{
    DeviceId, FaultRecord, MAX_PAYLOAD, StepResult, Syscall, SyscallReturn, TaskId, TaskIndex,
    TaskStatus,
};
use crate::capacity::FAULT_PARTS;

/// A payload that a task received: up to [`MAX_PAYLOAD`] bytes in the memory of the task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Payload {
    /// The number of valid bytes.
    pub len: u16,
    /// The bytes. Only the first `len` are valid.
    pub bytes: [u8; MAX_PAYLOAD],
}

impl Payload {
    /// An empty payload.
    pub const EMPTY: Payload = Payload {
        len: 0,
        bytes: [0; MAX_PAYLOAD],
    };

    /// Copies a slice into a payload. A slice longer than [`MAX_PAYLOAD`] gives a payload whose
    /// `len` is the slice length and whose bytes are cut.
    pub fn from_slice(data: &[u8]) -> Payload {
        let mut payload = Payload::EMPTY;
        for (target, source) in payload.bytes.iter_mut().zip(data.iter()) {
            *target = *source;
        }
        payload.len = u16::try_from(data.len()).unwrap_or(u16::MAX);
        payload
    }

    /// Gives the valid bytes, or `None` when `len` is more than [`MAX_PAYLOAD`].
    pub fn as_slice(&self) -> Option<&[u8]> {
        self.bytes.get(..usize::from(self.len))
    }
}

/// A request that a receive returned, with its payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Incoming {
    /// The sender. A reply names this identity.
    pub sender: TaskId,
    /// The operation code that the sender chose.
    pub op: u16,
    /// The request payload.
    pub payload: Payload,
}

/// What a receive returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Received {
    /// Notification bits.
    Notified(u32),
    /// A request.
    Request(Incoming),
}

/// The result of a send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendOutcome {
    /// The receiver replied with this code; the reply bytes are in the caller's buffer.
    Replied {
        /// The result code of the receiver.
        code: u16,
        /// The number of reply bytes copied into the buffer.
        len: usize,
    },
    /// The receiver faulted or restarted before it replied.
    ReceiverFailed,
}

/// The result of a reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyOutcome {
    /// The sender received the reply.
    Delivered,
    /// No sender with that identity waits; the reply was discarded.
    Discarded,
}

/// The task interface. Each port implements [`Sys::syscall`] and [`Sys::log`].
///
/// A kernel result that does not match the call is a kernel defect. The provided methods turn it
/// into a panic system call, so that the fault policy of the caller's band applies.
///
/// The arm and disarm calls of the timer are not here: only the timer handle makes them
/// (SPH-PORT-014).
pub trait Sys {
    /// Makes one system call. `outbox` holds the bytes that the call sends, and `inbox` receives
    /// the bytes of a request or a reply (SPH-KRN-002). Both stay valid until the call returns.
    fn syscall(&self, call: Syscall, outbox: &[u8], inbox: &mut [u8]) -> SyscallReturn;

    /// Makes a system call that sends and receives no bytes.
    fn call(&self, call: Syscall) -> SyscallReturn {
        self.syscall(call, &[], &mut [])
    }

    /// Writes a diagnostic event: a static label and one value (SPH-PORT-005). It does not block
    /// and does not change kernel state. A port may discard it.
    fn log(&self, label: &'static str, value: i64);

    /// Waits for notification bits in `mask`, or for a request when `accept_requests` is true.
    /// A request arrives in an inbox of [`MAX_PAYLOAD`] bytes, so it is never cut (SPH-KRN-024).
    fn recv(&self, mask: u32, accept_requests: bool) -> Received {
        let mut payload = Payload::EMPTY;
        let result = self.syscall(
            Syscall::Recv {
                mask,
                accept_requests,
            },
            &[],
            &mut payload.bytes,
        );
        if let SyscallReturn::Notified(bits) = result {
            return Received::Notified(bits);
        }
        if let SyscallReturn::Request(request) = result {
            payload.len = request.len;
            return Received::Request(Incoming {
                sender: request.sender,
                op: request.op,
                payload,
            });
        }
        self.fail()
    }

    /// Sets notification bits of a task.
    fn post(&self, to: TaskIndex, bits: u32) {
        let result = self.call(Syscall::Post { to, bits });
        self.expect_done(result);
    }

    /// Sends a request and waits for the reply, which arrives in `reply`. A reply longer than
    /// `reply` is cut. A payload of more than [`MAX_PAYLOAD`] bytes faults the caller.
    fn send(&self, to: TaskIndex, op: u16, payload: &[u8], reply: &mut [u8]) -> SendOutcome {
        let len = u16::try_from(payload.len()).unwrap_or(u16::MAX);
        let capacity = reply.len().min(MAX_PAYLOAD);
        let reply_capacity = u16::try_from(capacity).unwrap_or(0);
        let result = self.syscall(
            Syscall::Send {
                to,
                op,
                len,
                reply_capacity,
            },
            payload,
            reply,
        );
        if let SyscallReturn::Reply { code, len } = result {
            return SendOutcome::Replied {
                code,
                len: usize::from(len),
            };
        }
        if let SyscallReturn::ReceiverFailed = result {
            return SendOutcome::ReceiverFailed;
        }
        self.fail()
    }

    /// Replies to a request.
    fn reply(&self, to: TaskId, code: u16, payload: &[u8]) -> ReplyOutcome {
        let len = u16::try_from(payload.len()).unwrap_or(u16::MAX);
        let result = self.syscall(Syscall::Reply { to, code, len }, payload, &mut []);
        if let SyscallReturn::Done = result {
            return ReplyOutcome::Delivered;
        }
        if let SyscallReturn::ReplyDiscarded = result {
            return ReplyOutcome::Discarded;
        }
        self.fail()
    }

    /// Reads the monotonic time in microseconds.
    fn now_us(&self) -> u64 {
        let result = self.call(Syscall::Now);
        if let SyscallReturn::Now(time) = result {
            return time;
        }
        self.fail()
    }

    /// Reads the unique ID of the device, or `None` when the device has none (SPH-PORT-079). Each
    /// task can make this call (SPH-KRN-084).
    fn device_id(&self) -> Option<DeviceId> {
        let result = self.call(Syscall::DeviceId);
        if let SyscallReturn::DeviceId(id) = result {
            return id;
        }
        self.fail()
    }

    /// Unmasks an interrupt that the caller owns.
    fn unmask_irq(&self, irq: u8) {
        let result = self.call(Syscall::UnmaskIrq { irq });
        self.expect_done(result);
    }

    /// Restarts a QM task. Supervisor only.
    fn restart(&self, task: TaskIndex) {
        let result = self.call(Syscall::Restart { task });
        self.expect_done(result);
    }

    /// Reads the fault record, one part for each 32 tasks of the task capacity. Supervisor only
    /// (SPH-KRN-064).
    fn faults(&self) -> FaultRecord {
        let mut record = FaultRecord::CLEAR;
        for part in 0..FAULT_PARTS {
            let result = self.call(Syscall::Faults { part });
            let SyscallReturn::Faults(read) = result else {
                self.fail()
            };
            record.apply(part, &read);
        }
        record
    }

    /// Faults another task with the kind `Reported`. Only a task with the grant
    /// (SPH-KRN-080).
    fn report_fault(&self, task: TaskIndex) {
        let result = self.call(Syscall::ReportFault { task });
        self.expect_done(result);
    }

    /// Reads whether a task is stopped and its generation. Only a task with the grant
    /// (SPH-KRN-081).
    fn task_state(&self, task: TaskIndex) -> TaskStatus {
        let result = self.call(Syscall::TaskState { task });
        if let SyscallReturn::TaskState(status) = result {
            return status;
        }
        self.fail()
    }

    /// Runs the next step of the self-test list of the target, and gives its index and whether it
    /// passed. Only a task with the grant (SPH-SHIM-060). The time of the step counts against the
    /// budget of the caller.
    fn self_test(&self) -> StepResult {
        let result = self.call(Syscall::SelfTest);
        if let SyscallReturn::SelfTest(step) = result {
            return step;
        }
        self.fail()
    }

    /// Faults the caller. The kernel does not return from this call.
    fn fail(&self) -> ! {
        // HA-ALLOW(HA-BOUNDED-LOOP): the panic call does not return; the loop only satisfies the type.
        loop {
            let _ = self.call(Syscall::Panic);
        }
    }

    /// Faults the caller unless the result is [`SyscallReturn::Done`].
    fn expect_done(&self, result: SyscallReturn) {
        if let SyscallReturn::Done = result {
            return;
        }
        self.fail()
    }
}
