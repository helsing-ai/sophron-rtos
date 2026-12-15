// @relation(SPH-KRN-002, SPH-KRN-005, SPH-STK-031, SPH-KRN-083, SPH-KRN-085, SPH-PORT-080, SPH-SHIM-060, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The system-call interface between a task and the kernel core.

#[cfg(doc)]
use crate::capacity::FAULT_PARTS;
use crate::capacity::{MAX_TASKS, TaskMask};

/// The maximum payload of a request or a reply in bytes (SPH-KRN-005).
pub const MAX_PAYLOAD: usize = 128;

/// The position of a task in the task table.
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TaskIndex(pub u8);

impl TaskIndex {
    /// Gives the index as a `usize`, for table access.
    pub fn as_usize(self) -> usize {
        usize::from(self.0)
    }

    /// Gives the bit of this task in a task mask, or 0 when the index is not below the task
    /// capacity (SPH-KRN-087).
    pub fn bit(self) -> TaskMask {
        if usize::from(self.0) >= MAX_TASKS {
            return 0;
        }
        TaskMask::from(1u8) << self.0
    }
}

/// Tells whether the bit of task `task` is set in a task mask (SPH-PROC-059). A task at or past
/// the task capacity has no bit. The lemmas after it give F\* the bit rules of `&`, `|`, `!` and
/// [`TaskIndex::bit`] at the default task capacity, so that a proof states each task mask task by
/// task; F\* proves each of them.
#[cfg(hax)]
#[cfg(not(any(sophron_tasks = "64", sophron_tasks = "128")))]
#[hax_lib::fstar::after(
    r#"
let lemma_task_bit_is_shift (t: u8)
    : Lemma (requires v t < 32) (ensures impl_TaskIndex__bit (TaskIndex t) == (mk_u32 1 <<! t)) = ()

let lemma_task_has_bit_get_bit (x: u32) (n: u8 {v n < 32})
    : Lemma (task_has_bit x n <==> get_bit x (sz (v n)) == 1) =
  lemma_task_bit_is_shift n;
  let b = mk_u32 1 <<! n in
  let y = x &. b in
  let aux (k: usize {v k < 32}) : Lemma (get_bit y k == (if v k = v n then get_bit x k else 0)) =
    Hs_sophron_task.Capacity.lemma_get_bit_one_shl n k
  in
  Classical.forall_intro aux;
  Classical.forall_intro Hs_sophron_task.Capacity.lemma_get_bit_zero;
  if get_bit x (sz (v n)) = 0 then lemma_int_t_eq_via_bits y (mk_u32 0)
  else (aux (sz (v n)); Hs_sophron_task.Capacity.lemma_get_bit_zero (sz (v n)))

let lemma_task_has_bit_high (x: u32) (n: u8)
    : Lemma (requires v n >= 32) (ensures task_has_bit x n == false)
      [SMTPat (task_has_bit x n)] =
  logand_lemma x (mk_u32 0)

let lemma_task_has_bit_or (x y: u32) (n: u8)
    : Lemma (requires v n < 32)
      (ensures task_has_bit (x |. y) n == (task_has_bit x n || task_has_bit y n))
      [SMTPat (task_has_bit (x |. y) n)] =
  lemma_task_has_bit_get_bit x n;
  lemma_task_has_bit_get_bit y n;
  lemma_task_has_bit_get_bit (x |. y) n

let lemma_task_has_bit_and (x y: u32) (n: u8)
    : Lemma (requires v n < 32)
      (ensures task_has_bit (x &. y) n == (task_has_bit x n && task_has_bit y n))
      [SMTPat (task_has_bit (x &. y) n)] =
  lemma_task_has_bit_get_bit x n;
  lemma_task_has_bit_get_bit y n;
  lemma_task_has_bit_get_bit (x &. y) n

let lemma_task_has_bit_not (x: u32) (n: u8)
    : Lemma (requires v n < 32)
      (ensures task_has_bit (~.x) n == not (task_has_bit x n))
      [SMTPat (task_has_bit (~.x) n)] =
  lemma_task_has_bit_get_bit x n;
  lemma_task_has_bit_get_bit (~.x) n

let lemma_task_has_bit_zero (n: u8)
    : Lemma (task_has_bit (mk_u32 0) n == false)
      [SMTPat (task_has_bit (mk_u32 0) n)] =
  logand_lemma (mk_u32 0) (impl_TaskIndex__bit (TaskIndex n))

let lemma_task_has_bit_max (n: u8)
    : Lemma (requires v n < 32) (ensures task_has_bit (mk_u32 4294967295) n == true)
      [SMTPat (task_has_bit (mk_u32 4294967295) n)] =
  lemma_task_has_bit_get_bit (mk_u32 4294967295) n;
  lemma_task_has_bit_get_bit (~.(mk_u32 0)) n;
  lognot_lemma (mk_u32 0);
  Hs_sophron_task.Capacity.lemma_get_bit_zero (sz (v n))

/// The mask `(one << count) - 1`, with `one` the value 1, holds exactly the tasks below `count`.
let lemma_task_has_bit_below (one: u32) (count: u8)
    : Lemma (requires v one == 1 /\ v count < 32)
      (ensures forall (t: u8).
        task_has_bit (Core_models.Num.impl_u32__wrapping_sub (one <<! count) (mk_u32 1)) t ==
        (v t < v count)) =
  let m = Core_models.Num.impl_u32__wrapping_sub (one <<! count) (mk_u32 1) in
  FStar.Math.Lemmas.pow2_lt_compat 32 (v count);
  FStar.Math.Lemmas.small_mod (pow2 (v count)) (pow2 32);
  assert (v (one <<! count) == pow2 (v count));
  FStar.Math.Lemmas.small_mod (pow2 (v count) - 1) (pow2 32);
  assert (v m == pow2 (v count) - 1);
  assert (m == mk_int #U32 (pow2 (v count) - 1));
  let each (t: u8) : Lemma (task_has_bit m t == (v t < v count)) =
    if v t < 32 then begin
      lemma_task_has_bit_get_bit m t;
      Rust_primitives.BitVectors.get_bit_pow2_minus_one #U32 (v count) (sz (v t))
    end
  in
  Classical.forall_intro each

/// All ones holds exactly the tasks below the task capacity.
let lemma_task_has_bit_all (t: u8)
    : Lemma (task_has_bit (mk_u32 4294967295) t == (v t < 32)) =
  if v t < 32 then lemma_task_has_bit_max t

let lemma_task_has_bit_own (i n: u8)
    : Lemma (task_has_bit (impl_TaskIndex__bit (TaskIndex i)) n == (v i = v n && v n < 32))
      [SMTPat (task_has_bit (impl_TaskIndex__bit (TaskIndex i)) n)] =
  if v n >= 32 then logand_lemma (impl_TaskIndex__bit (TaskIndex i)) (mk_u32 0)
  else if v i >= 32 then logand_lemma (mk_u32 0) (impl_TaskIndex__bit (TaskIndex n))
  else begin
    lemma_task_bit_is_shift i;
    lemma_task_has_bit_get_bit (impl_TaskIndex__bit (TaskIndex i)) n;
    Hs_sophron_task.Capacity.lemma_get_bit_one_shl i (sz (v n))
  end
"#
)]
pub fn task_has_bit(mask: TaskMask, task: u8) -> bool {
    mask & TaskIndex(task).bit() != 0
}

/// The identity of one instance of a task: its index and its restart generation (SPH-KRN-041).
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskId {
    /// The position in the task table.
    pub index: TaskIndex,
    /// The number of restarts of the task, modulo 2^16.
    pub generation: u16,
}

/// The kind of a task fault (SPH-KRN-060).
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultKind {
    /// The task accessed memory outside its grants.
    MemoryAccess,
    /// The task executed an illegal instruction.
    IllegalInstruction,
    /// The task panicked.
    Panic,
    /// The task used more than its budget in one activation (SPH-KRN-051).
    BudgetOverrun,
    /// The task made a system call that the image table does not permit (SPH-KRN-070).
    SyscallViolation,
    /// Another task with the grant of the fault report faulted the task (SPH-KRN-080). The kind
    /// does not state the reason; the reporter records it.
    Reported,
}

/// Whether a task is stopped, and its generation, as the task state query gives it (SPH-KRN-081).
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskStatus {
    /// True when the task is stopped: it faulted, and the supervisor has not restarted it.
    pub stopped: bool,
    /// The number of restarts of the task, modulo 2^16.
    pub generation: u16,
}

/// The result of one step of the self-test list of the target (SPH-SHIM-060).
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepResult {
    /// The index of the step in the self-test list of the target.
    pub step: u8,
    /// True when the step found no fault and ended within its time bound.
    pub passed: bool,
}

/// The largest number of bits of a device ID (SPH-KRN-085).
pub const MAX_DEVICE_ID_BITS: u8 = 128;

/// The unique ID of a device, which the chip layer reads (SPH-KRN-085, SPH-STK-034). A value holds
/// 1 to 128 bits, has no set bit above its length, and is not erased (SPH-PORT-080).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceId {
    words: [u32; 4],
    bits: u8,
}

impl DeviceId {
    /// Makes a device ID from its words, bit 0 of the ID in bit 0 of word 0, and its length in
    /// bits. Gives `None` for a length of 0 or more than 128 bits, for a set bit above the length,
    /// and for an erased ID, whose bits are all 0 or all 1 (SPH-PORT-080).
    pub fn new(words: [u32; 4], bits: u8) -> Option<DeviceId> {
        let empty = bits == 0;
        let too_long = bits > MAX_DEVICE_ID_BITS;
        if empty || too_long {
            return None;
        }
        let masks = masks_of(bits);
        let (m0, m1, m2, m3) = (masks[0], masks[1], masks[2], masks[3]);
        let (w0, w1, w2, w3) = (words[0], words[1], words[2], words[3]);
        // The four words are written out, not looped, so that the F* model needs no iterator.
        let outside = (w0 & !m0) | (w1 & !m1) | (w2 & !m2) | (w3 & !m3);
        let ones = (w0 & m0) | (w1 & m1) | (w2 & m2) | (w3 & m3);
        let zeros = (!w0 & m0) | (!w1 & m1) | (!w2 & m2) | (!w3 & m3);
        let erased = ones == 0 || zeros == 0;
        if outside != 0 || erased {
            return None;
        }
        Some(DeviceId { words, bits })
    }

    /// Gives the words of the ID, bit 0 of the ID in bit 0 of word 0. Each bit above the length is
    /// 0.
    pub fn words(&self) -> [u32; 4] {
        self.words
    }

    /// Gives the length of the ID in bits, from 1 to 128.
    pub fn bits(&self) -> u8 {
        self.bits
    }
}

/// Gives the mask of the bits of an ID of `bits` bits in each of its four words.
fn masks_of(bits: u8) -> [u32; 4] {
    let total = u32::from(bits);
    [
        word_mask(total, 0),
        word_mask(total, 32),
        word_mask(total, 64),
        word_mask(total, 96),
    ]
}

/// Gives the mask of the bits of an ID of `total` bits in the word that starts at bit `first`.
fn word_mask(total: u32, first: u32) -> u32 {
    let rest = total.saturating_sub(first);
    let full = rest >= 32;
    if full {
        return u32::MAX;
    }
    let empty = rest == 0;
    if empty {
        return 0;
    }
    // `rest` is from 1 to 31 here, so the shift is in range.
    u32::MAX >> 32u32.wrapping_sub(rest)
}

#[cfg(kani)]
impl kani::Arbitrary for DeviceId {
    fn any() -> Self {
        let made = DeviceId::new(kani::any(), kani::any());
        kani::assume(made.is_some());
        let Some(id) = made else {
            return DeviceId {
                words: [1, 0, 0, 0],
                bits: 2,
            };
        };
        id
    }
}

/// The fault state of each task, as the supervisor reads it (SPH-KRN-064).
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaultRecord {
    /// The fault of each task index, or `None` for a task that has not faulted.
    pub faults: [Option<FaultKind>; MAX_TASKS],
}

impl FaultRecord {
    /// A record with no fault.
    pub const CLEAR: FaultRecord = FaultRecord {
        faults: [None; MAX_TASKS],
    };

    /// Gives part `part` of the record: the faults of tasks `32 × part` to `32 × part + 31`. A task
    /// at or above the task capacity has no fault.
    pub fn part(&self, part: u8) -> FaultPart {
        let mut kinds = [None; FAULT_PART_TASKS];
        let first = usize::from(part).saturating_mul(FAULT_PART_TASKS);
        // An index loop, not `iter_mut`, because hax extracts no mutation through an iterator of
        // `&mut` (HAX0003, SPH-PROC-051). HA-NO-PANIC site allowance: `offset` is below
        // FAULT_PART_TASKS, the length of `kinds`.
        #[allow(
            clippy::needless_range_loop,
            clippy::indexing_slicing,
            reason = "hax extracts the index loop; offset < FAULT_PART_TASKS, the loop bound"
        )]
        for offset in 0..FAULT_PART_TASKS {
            // A let-else, not `copied` and `flatten`, because the F* library of the hax pin models
            // neither (SPH-PROC-051).
            let Some(fault) = self.faults.get(first.saturating_add(offset)) else {
                continue;
            };
            kinds[offset] = *fault;
        }
        FaultPart { kinds }
    }

    /// Writes part `index` into the record. The tasks of the part at or above the task capacity
    /// are ignored.
    pub fn apply(&mut self, index: u8, part: &FaultPart) {
        let first = usize::from(index).saturating_mul(FAULT_PART_TASKS);
        // An index loop, not `get_mut`, because hax extracts no mutation through a returned `&mut`
        // (HAX0003, SPH-PROC-051).
        // The loop ends at the task capacity, so each task of the loop is inside `faults`. An `if`,
        // not `min`, because the F* library of the hax pin models no `min` (SPH-PROC-051).
        let mut end = first.saturating_add(FAULT_PART_TASKS);
        if end > MAX_TASKS {
            end = MAX_TASKS;
        }
        for task in first..end {
            // HA-NO-PANIC site allowance: `task` is below MAX_TASKS, the length of `faults`, and
            // `task - first` is below FAULT_PART_TASKS, the length of `kinds`.
            #[allow(
                clippy::indexing_slicing,
                clippy::arithmetic_side_effects,
                reason = "first <= task < min(first + FAULT_PART_TASKS, MAX_TASKS), the loop bounds"
            )]
            {
                self.faults[task] = part.kinds[task - first];
            }
        }
    }
}

/// The number of tasks of one part of the fault record: the faults that the result words of one
/// fault query hold (SPH-KRN-064).
pub const FAULT_PART_TASKS: usize = 32;

/// One part of the fault record, as one fault query gives it (SPH-KRN-064). The query names the
/// part, so the part holds no index: a result of the size of one part keeps each system call
/// result, and each outcome of the kernel core, as small as a record of 32 tasks.
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaultPart {
    /// The fault of each task of the part, or `None` for a task that has not faulted.
    pub kinds: [Option<FaultKind>; FAULT_PART_TASKS],
}

/// A request that a receive returns (SPH-KRN-024). The payload bytes are in the inbox of the
/// receiver (SPH-KRN-002).
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    /// The sender. A reply names this identity.
    pub sender: TaskId,
    /// The operation code that the sender chose.
    pub op: u16,
    /// The number of payload bytes in the inbox.
    pub len: u16,
}

/// A system call.
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Syscall {
    /// Wait for notifications in `mask`, and for requests when `accept_requests` is true.
    Recv {
        /// The notification bits to wait for.
        mask: u32,
        /// True when a request ends the wait.
        accept_requests: bool,
    },
    /// Set notification bits of a task.
    Post {
        /// The task to post to.
        to: TaskIndex,
        /// The bits to set.
        bits: u32,
    },
    /// Send the first `len` bytes of the outbox as a request, and wait for the reply in the inbox
    /// (SPH-KRN-040).
    Send {
        /// The receiver.
        to: TaskIndex,
        /// The operation code.
        op: u16,
        /// The number of payload bytes in the outbox.
        len: u16,
        /// The number of bytes that the inbox holds for the reply.
        reply_capacity: u16,
    },
    /// Reply to a request with the first `len` bytes of the outbox (SPH-KRN-041).
    Reply {
        /// The sender of the request.
        to: TaskId,
        /// The result code.
        code: u16,
        /// The number of payload bytes in the outbox.
        len: u16,
    },
    /// Arm the timer of the caller.
    SetTimer {
        /// The absolute deadline in microseconds.
        deadline_us: u64,
        /// The notification bits to post at the deadline.
        bits: u32,
    },
    /// Disarm the timer of the caller.
    ClearTimer,
    /// Read the monotonic time.
    Now,
    /// Unmask an interrupt that the caller owns.
    UnmaskIrq {
        /// The interrupt number.
        irq: u8,
    },
    /// Fault the caller with the kind "panic".
    Panic,
    /// Restart a QM task. Supervisor only.
    Restart {
        /// The task to restart.
        task: TaskIndex,
    },
    /// Read one part of the fault record. Supervisor only (SPH-KRN-064).
    Faults {
        /// The part to read, below [`FAULT_PARTS`].
        part: u8,
    },
    /// Fault another task with the kind `Reported`. Only a task with the grant
    /// (SPH-KRN-080).
    ReportFault {
        /// The task to fault.
        task: TaskIndex,
    },
    /// Read whether a task is stopped and its generation. Only a task with the grant (SPH-KRN-081).
    TaskState {
        /// The task to read.
        task: TaskIndex,
    },
    /// Read the unique ID of the device. Each task (SPH-KRN-083, SPH-KRN-084).
    DeviceId,
    /// Run the next step of the self-test list of the target. Only a task with the grant
    /// (SPH-SHIM-060).
    SelfTest,
}

/// The result of a system call.
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyscallReturn {
    /// The call is complete and has no value.
    Done,
    /// A receive returned these notification bits.
    Notified(u32),
    /// A receive returned a request.
    Request(Request),
    /// A send received this reply. The reply bytes are in the inbox of the sender.
    Reply {
        /// The result code of the receiver.
        code: u16,
        /// The number of reply bytes in the inbox.
        len: u16,
    },
    /// A send ended because the receiver faulted or restarted (SPH-KRN-042).
    ReceiverFailed,
    /// A reply was discarded because no matching sender waits (SPH-KRN-041).
    ReplyDiscarded,
    /// The time in microseconds.
    Now(u64),
    /// One part of the fault record.
    Faults(FaultPart),
    /// The state of the task that a task state query names.
    TaskState(TaskStatus),
    /// The unique ID of the device, or `None` when the device has none (SPH-KRN-083).
    DeviceId(Option<DeviceId>),
    /// The result of the self-test step that the call ran (SPH-SHIM-060).
    SelfTest(StepResult),
    /// The kernel core granted a self-test call. The shim core runs the step, and gives the task
    /// [`SyscallReturn::SelfTest`] in place of this result (SPH-SHIM-060).
    SelfTestGranted,
}
