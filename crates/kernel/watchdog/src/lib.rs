// @relation(SPH-STK-047, SPH-SUP-020, SPH-SUP-021, SPH-SUP-022, SPH-SUP-023, SPH-SUP-024, SPH-SUP-025, SPH-PROC-052, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron watchdog task: the watch windows of the tasks, and the service of the hardware
//! watchdogs.
//!
//! [`check_in`] and [`tick`] are the window rules as pure functions (SPH-SUP-020 to SPH-SUP-023).
//! [`run`] is the task: it arms the hardware watchdogs, takes the check-ins, reports each task
//! outside its window with the fault report, and services the hardware watchdogs until a watched
//! safety task leaves its window (SPH-SUP-024).
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::float_arithmetic,
    clippy::integer_division,
    clippy::large_stack_arrays,
    clippy::mem_forget,
    clippy::string_slice
)]

use hs_sophron_task::{MAX_TASKS, Received, Sys, TaskIndex, TaskMask, TaskStatus, Timer};

/// The microseconds of one tenth of a second, the unit of a watch window in the manifest
/// (SPH-BLD-024).
const MICROSECONDS_PER_DS: u64 = 100_000;

/// The result code of a check-in reply.
pub const CODE_DONE: u16 = 0;

/// A hardware watchdog, internal or external (SPH-SUP-025).
pub trait Watchdog {
    /// Starts the watchdog. It resets the system when it is not serviced within `timeout_us` of
    /// the previous service, or when it is serviced earlier than `earliest_us` after it. An
    /// `earliest_us` of 0 permits each service.
    fn arm(&mut self, timeout_us: u32, earliest_us: u32);
    /// Services the watchdog.
    fn service(&mut self);
}

/// No hardware watchdog, for a system that only watches the windows of its tasks, for example on
/// the host port.
impl Watchdog for () {
    fn arm(&mut self, _timeout_us: u32, _earliest_us: u32) {}

    fn service(&mut self) {}
}

/// Two hardware watchdogs that the watchdog task arms and services together, for example the
/// watchdog of the chip and an external one.
impl<A: Watchdog, B: Watchdog> Watchdog for (A, B) {
    fn arm(&mut self, timeout_us: u32, earliest_us: u32) {
        self.0.arm(timeout_us, earliest_us);
        self.1.arm(timeout_us, earliest_us);
    }

    fn service(&mut self) {
        self.0.service();
        self.1.service();
    }
}

/// The timing of the service of the hardware watchdogs. The service period is inside the window
/// of each hardware watchdog, with a margin for the tolerance of its clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Service {
    /// The time between two services.
    pub period_us: u32,
    /// The timeout of each hardware watchdog.
    pub timeout_us: u32,
    /// The earliest service of each hardware watchdog after the previous one; 0 for none.
    pub earliest_us: u32,
}

/// The watch window of one task, from its previous check-in (SPH-SUP-020).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WatchWindow {
    /// The window opens this long after the previous check-in.
    pub min_us: u64,
    /// The window closes this long after the previous check-in.
    pub max_us: u64,
}

/// What the watchdog task watches: the window of each task, and which tasks are safety tasks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Watch {
    /// The window of each task index, or `None` for a task that it does not watch.
    pub windows: [Option<WatchWindow>; MAX_TASKS],
    /// Bit `n` set: task `n` is a safety task.
    pub safety: TaskMask,
    /// The supervisor, which checks in with a post (SPH-SUP-021).
    pub supervisor: TaskIndex,
    /// The notification bit of the check-in of the supervisor.
    pub check_in_bit: u32,
}

impl Watch {
    /// Gives the watch of the generated declarations: the minimum and the maximum of each window
    /// in tenths of a second, with a maximum of 0 for a task that is not watched, the safety tasks,
    /// the supervisor and its check-in bit (SPH-BLD-024).
    pub fn from_declarations(
        min_ds: &[u16; MAX_TASKS],
        max_ds: &[u16; MAX_TASKS],
        safety: TaskMask,
        supervisor: TaskIndex,
        check_in_bit: u32,
    ) -> Watch {
        let mut windows = [None; MAX_TASKS];
        for (index, slot) in windows.iter_mut().enumerate() {
            let (Some(min), Some(max)) = (min_ds.get(index), max_ds.get(index)) else {
                continue;
            };
            if *max == 0 {
                continue;
            }
            *slot = Some(WatchWindow {
                min_us: u64::from(*min).saturating_mul(MICROSECONDS_PER_DS),
                max_us: u64::from(*max).saturating_mul(MICROSECONDS_PER_DS),
            });
        }
        Watch {
            windows,
            safety,
            supervisor,
            check_in_bit,
        }
    }

    fn window(&self, task: TaskIndex) -> Option<WatchWindow> {
        // A let-else, not `Option::copied`, because the F* library of the hax pin gives no model of
        // `copied` (SPH-PROC-052).
        let Some(window) = self.windows.get(task.as_usize()) else {
            return None;
        };
        *window
    }

    fn is_safety(&self, task: TaskIndex) -> bool {
        self.safety & task.bit() != 0
    }
}

/// The start of the current window of one task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    /// The generation of the task when the window started.
    pub generation: u16,
    /// The time of the previous check-in, or `None` while the task is stopped or before the
    /// watchdog task first finds it running.
    pub since_us: Option<u64>,
}

impl Anchor {
    const NONE: Anchor = Anchor {
        generation: 0,
        since_us: None,
    };
}

/// The state of the watchdog task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Watching {
    /// The anchor of each task index.
    pub anchors: [Anchor; MAX_TASKS],
    /// True after a watched safety task left its window: the hardware watchdogs get no service
    /// again (SPH-SUP-024).
    pub failed: bool,
}

impl Watching {
    /// The state at the start of the watchdog task.
    pub const START: Watching = Watching {
        anchors: [Anchor::NONE; MAX_TASKS],
        failed: false,
    };

    fn anchor(&self, task: TaskIndex) -> Anchor {
        // A let-else, not `Option::copied`, because the F* library of the hax pin gives no model of
        // `copied` (SPH-PROC-052).
        let Some(anchor) = self.anchors.get(task.as_usize()) else {
            return Anchor::NONE;
        };
        *anchor
    }
}

/// Gives `state` with `anchor` for `task`. The function is outside the impl block of [`Watching`],
/// because hax reads no contract of a method there. The anchors are updated by value, with no
/// mutable reference, because hax does not extract a mutation through `get_mut` (HAX0003,
/// SPH-PROC-052).
#[cfg_attr(hax, hax_lib::ensures(|result| hax_lib::Prop::from(result.failed == state.failed)
    & hax_lib::Prop::from(
        usize::from(task.0) >= MAX_TASKS || same_anchor(result.anchor(task), anchor),
    )
    & hax_lib::forall(|index: u8| anchor_after(state, &result, task, anchor, index))))]
fn set_anchor(state: &Watching, task: TaskIndex, anchor: Anchor) -> Watching {
    let mut anchors = state.anchors;
    let index = task.as_usize();
    if index < MAX_TASKS {
        // HA-NO-PANIC site allowance: the index cannot be out of bounds.
        #[allow(
            clippy::indexing_slicing,
            reason = "index < MAX_TASKS, shown by the guard above"
        )]
        {
            anchors[index] = anchor;
        }
    }
    Watching {
        anchors,
        failed: state.failed,
    }
}

/// The verdict on one check-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The check-in is inside the window, or starts the first window; a new window starts.
    Accepted,
    /// The check-in is before the window opens: a fault of the task (SPH-SUP-022).
    Early,
    /// The task has no window.
    Unwatched,
}

/// Applies one check-in of `task` in generation `generation` at `now_us` (SPH-SUP-020,
/// SPH-SUP-022). A check-in of a new generation starts the first window of the restarted task.
#[cfg_attr(hax, hax_lib::ensures(|(next, verdict)| check_in_obeys(
    watch, state, task, generation, now_us, &next, verdict,
)))]
pub fn check_in(
    watch: &Watch,
    state: &Watching,
    task: TaskIndex,
    generation: u16,
    now_us: u64,
) -> (Watching, Verdict) {
    let Some(window) = watch.window(task) else {
        return (*state, Verdict::Unwatched);
    };
    let anchor = state.anchor(task);
    let started = Anchor {
        generation,
        since_us: Some(now_us),
    };
    let restarted = anchor.generation != generation;
    let (false, Some(since)) = (restarted, anchor.since_us) else {
        return (set_anchor(state, task, started), Verdict::Accepted);
    };
    let opens = since.saturating_add(window.min_us);
    if now_us < opens {
        let mut next = set_anchor(state, task, Anchor::NONE);
        next.failed = state.failed || watch.is_safety(task);
        return (next, Verdict::Early);
    }
    (set_anchor(state, task, started), Verdict::Accepted)
}

/// The result of one check of the windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tick {
    /// Bit `n` set: task `n` did not check in before its window closed (SPH-SUP-022).
    pub late: TaskMask,
    /// The earliest time at which a window closes, or `None` when no window is open.
    pub next_us: Option<u64>,
    /// The state after the check.
    pub state: Watching,
}

/// Checks the window of each watched task at `now_us`, with the state of each task that the task
/// state query gives (SPH-SUP-022, SPH-SUP-023). A stopped task has no window. A task that the
/// check finds running in a new generation, or for the first time, starts its first window.
#[cfg_attr(hax, hax_lib::ensures(|result| hax_lib::Prop::from(!state.failed || result.state.failed)
    & hax_lib::forall(|index: u8| {
        tick_obeys(watch, state, statuses, now_us, &result, index, MAX_TASKS)
    })
    & hax_lib::implies(
        has_time(result.next_us),
        hax_lib::exists(|index: u8| {
            let next_us = time_or_zero(result.next_us);
            next_is_close_of(watch, state, statuses, now_us, next_us, index)
        }),
    )))]
#[cfg_attr(hax, hax_lib::fstar::options("--z3rlimit 200 --split_queries always"))]
pub fn tick(
    watch: &Watch,
    state: &Watching,
    statuses: &[TaskStatus; MAX_TASKS],
    now_us: u64,
) -> Tick {
    let mut result = Tick {
        late: 0,
        next_us: None,
        state: *state,
    };
    // An index loop, so that hax extracts it and F* proves the window rules for each task
    // (SPH-PROC-052).
    for index in 0..MAX_TASKS {
        #[cfg(hax)]
        hax_lib::loop_invariant!(|index: usize| hax_lib::Prop::from(
            !state.failed || result.state.failed
        ) & hax_lib::forall(|task: u8| tick_obeys(
            watch, state, statuses, now_us, &result, task, index
        )) & hax_lib::implies(
            has_time(result.next_us),
            hax_lib::exists(|task: u8| hax_lib::Prop::from(usize::from(task) < index)
                & hax_lib::Prop::from(next_is_close_of(
                    watch,
                    state,
                    statuses,
                    now_us,
                    time_or_zero(result.next_us),
                    task
                ))),
        ));
        let (Ok(task), Some(status)) = (u8::try_from(index), statuses.get(index)) else {
            continue;
        };
        result = tick_task(watch, &result, TaskIndex(task), *status, now_us);
    }
    result
}

/// Checks the window of one task; an unwatched task has none.
#[cfg_attr(hax, hax_lib::requires(usize::from(task.0) < MAX_TASKS))]
#[cfg_attr(hax, hax_lib::ensures(|next| hax_lib::Prop::from(
    tick_task_obeys(watch, result, task, status, now_us, &next),
)
    & hax_lib::forall(|index: u8| hax_lib::implies(
        index != task.0 && usize::from(index) < MAX_TASKS,
        has_bit(next.late, index) == has_bit(result.late, index)
            && same_anchor(
                next.state.anchor(TaskIndex(index)),
                result.state.anchor(TaskIndex(index)),
            ),
    ))))]
#[cfg_attr(hax, hax_lib::fstar::options("--z3rlimit 100 --split_queries always"))]
fn tick_task(
    watch: &Watch,
    result: &Tick,
    task: TaskIndex,
    status: TaskStatus,
    now_us: u64,
) -> Tick {
    let mut next = *result;
    let Some(window) = watch.window(task) else {
        return next;
    };
    let anchor = result.state.anchor(task);
    if status.stopped {
        let paused = Anchor {
            generation: anchor.generation,
            since_us: None,
        };
        next.state = set_anchor(&result.state, task, paused);
        return next;
    }
    let started = Anchor {
        generation: status.generation,
        since_us: Some(now_us),
    };
    let restarted = anchor.generation != status.generation;
    let (false, Some(since)) = (restarted, anchor.since_us) else {
        next.state = set_anchor(&result.state, task, started);
        next.next_us = earliest(next.next_us, now_us.saturating_add(window.max_us));
        return next;
    };
    let closes = since.saturating_add(window.max_us);
    if now_us >= closes {
        next.late = with_late(result.late, task);
        next.state = set_anchor(&result.state, task, Anchor::NONE);
        next.state.failed = result.state.failed || watch.is_safety(task);
        return next;
    }
    next.next_us = earliest(next.next_us, closes);
    next
}

/// Gives the late mask `late` with the bit of `task` set. The function states the bit rule as its
/// contract, so that F\* applies it in the proof of [`tick`] (SPH-PROC-052).
#[cfg_attr(hax, hax_lib::requires(usize::from(task.0) < MAX_TASKS))]
#[cfg_attr(hax, hax_lib::ensures(|result| hax_lib::forall(|index: u8| hax_lib::implies(
    usize::from(index) < MAX_TASKS,
    has_bit(result, index) == (has_bit(late, index) || index == task.0),
))))]
fn with_late(late: TaskMask, task: TaskIndex) -> TaskMask {
    late | task.bit()
}

/// Gives the earlier of two optional times.
#[cfg_attr(hax, hax_lib::ensures(|result| is_earliest(first, second, result)))]
fn earliest(first: Option<u64>, second: u64) -> Option<u64> {
    let Some(first) = first else {
        return Some(second);
    };
    // A comparison, not `Ord::min`, because the F* library of the hax pin gives no model of `min`
    // for an integer (SPH-PROC-052).
    if second < first {
        return Some(second);
    }
    Some(first)
}

/// Tells whether an optional time is present (SPH-PROC-052). A match, because the F\* library of
/// the hax pin states `is_some` only in one direction.
#[cfg(hax)]
fn has_time(time: Option<u64>) -> bool {
    let Some(_) = time else {
        return false;
    };
    true
}

/// Gives an optional time, or 0 when it is absent (SPH-PROC-052).
#[cfg(hax)]
fn time_or_zero(time: Option<u64>) -> u64 {
    let Some(time) = time else {
        return 0;
    };
    time
}

/// Tells whether a task has a window (SPH-PROC-052), for the same reason as [`has_time`].
#[cfg(hax)]
fn is_watched(window: Option<WatchWindow>) -> bool {
    let Some(_) = window else {
        return false;
    };
    true
}

/// Tells whether a verdict is early (SPH-PROC-052). A match, because F\* reads no derived
/// equality.
#[cfg(hax)]
fn is_early(verdict: Verdict) -> bool {
    let Verdict::Early = verdict else {
        return false;
    };
    true
}

/// Tells whether the anchor of task `index` after `set_anchor` is `anchor` for the task that it
/// sets, and the anchor before it for each other task (SPH-PROC-052).
#[cfg(hax)]
fn anchor_after(
    before: &Watching,
    after: &Watching,
    task: TaskIndex,
    anchor: Anchor,
    index: u8,
) -> bool {
    let expected = if index == task.0 && usize::from(task.0) < MAX_TASKS {
        anchor
    } else {
        before.anchor(TaskIndex(index))
    };
    same_anchor(after.anchor(TaskIndex(index)), expected)
}

/// Tells whether a check of one task obeys the window rules (SPH-PROC-052): the late bit of the
/// task is set exactly when it was set or the window closed, a stopped watched task has no window
/// after the check, `next_us` is the earlier of `next_us` before the check and the close time of
/// the task, and `failed` stays true and becomes true only when a safety task is late.
#[cfg(hax)]
fn tick_task_obeys(
    watch: &Watch,
    before: &Tick,
    task: TaskIndex,
    status: TaskStatus,
    now_us: u64,
    after: &Tick,
) -> bool {
    let window = watch.window(task);
    let anchor = before.state.anchor(task);
    let late = closed(window, anchor, status, now_us);
    let late_bit = has_bit(after.late, task.0) == (has_bit(before.late, task.0) || late);
    let paused =
        !(status.stopped && is_watched(window)) || !has_time(after.state.anchor(task).since_us);
    let failed = after.state.failed == (before.state.failed || (late && watch.is_safety(task)));
    let Some(closes) = closes_at(window, anchor, status, now_us) else {
        return late_bit && paused && failed && same_time(after.next_us, before.next_us);
    };
    late_bit && paused && failed && is_earliest(before.next_us, closes, after.next_us)
}

/// Tells whether a check-in obeys the window rules (SPH-PROC-052): it is early exactly when the
/// task has a window, the anchor holds the same generation and a time, and the time is before the
/// window opens. `failed` stays true, and becomes true only for an early check-in of a safety task.
/// An early check-in leaves the task with no window.
#[cfg(hax)]
fn check_in_obeys(
    watch: &Watch,
    state: &Watching,
    task: TaskIndex,
    generation: u16,
    now_us: u64,
    next: &Watching,
    verdict: Verdict,
) -> bool {
    let anchor = state.anchor(task);
    let mut early = false;
    if let (Some(window), Some(since)) = (watch.window(task), anchor.since_us) {
        early = anchor.generation == generation && now_us < since.saturating_add(window.min_us);
    }
    let failed = next.failed == (state.failed || (early && watch.is_safety(task)));
    let paused = !early || !has_time(next.anchor(task).since_us);
    is_early(verdict) == early && failed && paused
}

/// Tells whether `result` is the earlier of `first` and `second` (SPH-PROC-052).
#[cfg(hax)]
fn is_earliest(first: Option<u64>, second: u64, result: Option<u64>) -> bool {
    let Some(result) = result else {
        return false;
    };
    let Some(first) = first else {
        return result == second;
    };
    result <= first && result <= second && (result == first || result == second)
}

/// Tells whether bit `index` of a task mask is set (SPH-PROC-052). The lemmas after it give F\*
/// the bit rules of `|` and `<<` that the proof of [`tick`] needs; F\* proves each of them.
#[cfg(hax)]
#[cfg_attr(
    hax,
    hax_lib::fstar::after(
        r#"
let lemma_get_bit_zero (k: usize {v k < 32}) : Lemma (get_bit (mk_u32 0) k == 0) =
  reveal_opaque (`%get_bit) (get_bit #U32);
  FStar.Math.Lemmas.small_div 0 (pow2 (v k))

let lemma_get_bit_one_shl (n: u8 {v n < 32}) (k: usize {v k < 32})
    : Lemma (get_bit (mk_u32 1 <<! n) k == (if v k = v n then 1 else 0)) =
  reveal_opaque (`%get_bit) (get_bit #U32);
  if v k < v n then ()
  else begin
    let j = v k - v n in
    if j = 0 then ()
    else begin
      FStar.Math.Lemmas.pow2_le_compat j 1;
      FStar.Math.Lemmas.small_div 1 (pow2 j)
    end
  end

let lemma_has_bit_get_bit (x: u32) (n: u8 {v n < 32})
    : Lemma (has_bit x n <==> get_bit x (sz (v n)) == 1) =
  let b = mk_u32 1 <<! n in
  let y = x &. b in
  let aux (k: usize {v k < 32}) : Lemma (get_bit y k == (if v k = v n then get_bit x k else 0)) =
    lemma_get_bit_one_shl n k
  in
  Classical.forall_intro aux;
  Classical.forall_intro lemma_get_bit_zero;
  if get_bit x (sz (v n)) = 0 then lemma_int_t_eq_via_bits y (mk_u32 0)
  else (aux (sz (v n)); lemma_get_bit_zero (sz (v n)))

let lemma_has_bit_or (x: u32) (t: Hs_sophron_task.Abi.t_TaskIndex) (n: u8)
    : Lemma (requires v t._0 < 32 /\ v n < 32)
      (ensures has_bit (x |. Hs_sophron_task.Abi.impl_TaskIndex__bit t) n
        == (has_bit x n || v t._0 = v n))
      [SMTPat (has_bit (x |. Hs_sophron_task.Abi.impl_TaskIndex__bit t) n)] =
  lemma_has_bit_get_bit (x |. (mk_u32 1 <<! t._0)) n;
  lemma_has_bit_get_bit x n;
  lemma_get_bit_one_shl t._0 (sz (v n))

let lemma_has_bit_zero (n: u8)
    : Lemma (requires v n < 32) (ensures has_bit (mk_u32 0) n == false)
      [SMTPat (has_bit (mk_u32 0) n)] =
  logand_lemma (mk_u32 0) (mk_u32 1 <<! n)
"#
    )
)]
fn has_bit(mask: TaskMask, index: u8) -> bool {
    mask & TaskIndex(index).bit() != 0
}

/// Tells whether two optional times are equal (SPH-PROC-052), field by field, because F\* reads no
/// derived equality.
#[cfg(hax)]
fn same_time(first: Option<u64>, second: Option<u64>) -> bool {
    let (Some(first), Some(second)) = (first, second) else {
        return !has_time(first) && !has_time(second);
    };
    first == second
}

/// Tells whether two anchors are equal, field by field (SPH-PROC-052).
#[cfg(hax)]
fn same_anchor(first: Anchor, second: Anchor) -> bool {
    first.generation == second.generation && same_time(first.since_us, second.since_us)
}

/// Gives the time at which the window of a task with `window`, `anchor` and `status` closes after a
/// check at `now_us`, or `None` when the task has no open window after the check: it is unwatched,
/// stopped or late (SPH-PROC-052).
#[cfg(hax)]
fn closes_at(
    window: Option<WatchWindow>,
    anchor: Anchor,
    status: TaskStatus,
    now_us: u64,
) -> Option<u64> {
    let Some(window) = window else {
        return None;
    };
    if status.stopped {
        return None;
    }
    let (true, Some(since)) = (anchor.generation == status.generation, anchor.since_us) else {
        return Some(now_us.saturating_add(window.max_us));
    };
    let closes = since.saturating_add(window.max_us);
    if now_us >= closes {
        return None;
    }
    Some(closes)
}

/// Tells whether the window of a task with `window`, `anchor` and `status` closed at `now_us`: the
/// task is watched, runs in the generation of its anchor, has an anchor, and `now_us` is at or
/// after the close (SPH-PROC-052).
#[cfg(hax)]
fn closed(window: Option<WatchWindow>, anchor: Anchor, status: TaskStatus, now_us: u64) -> bool {
    let (Some(window), Some(since)) = (window, anchor.since_us) else {
        return false;
    };
    !status.stopped
        && anchor.generation == status.generation
        && now_us >= since.saturating_add(window.max_us)
}

/// Tells whether a check of task `index` obeys the window rules (SPH-PROC-052), with its state
/// `before` the check, and the result `after` it:
///
/// - the late bit is set exactly when the window of the task closed;
/// - a stopped watched task has no window after the check;
/// - an open window after the check closes no earlier than `next_us`.
#[cfg(hax)]
fn checked_task_obeys(
    watch: &Watch,
    before: &Watching,
    status: TaskStatus,
    now_us: u64,
    after: &Tick,
    index: u8,
) -> bool {
    let task = TaskIndex(index);
    let window = watch.window(task);
    let anchor = before.anchor(task);
    let late = has_bit(after.late, index) == closed(window, anchor, status, now_us);
    let stopped = status.stopped && is_watched(window);
    let paused = !stopped || !has_time(after.state.anchor(task).since_us);
    let Some(closes) = closes_at(window, anchor, status, now_us) else {
        return late && paused;
    };
    let Some(next) = after.next_us else {
        return false;
    };
    late && paused && next <= closes
}

/// Tells whether `tick` obeys the window rules for task `index` when it has checked the tasks below
/// `done` (SPH-PROC-052). A checked task obeys [`checked_task_obeys`]. A task not yet checked keeps
/// its anchor and is not late.
#[cfg(hax)]
fn tick_obeys(
    watch: &Watch,
    state: &Watching,
    statuses: &[TaskStatus; MAX_TASKS],
    now_us: u64,
    result: &Tick,
    index: u8,
    done: usize,
) -> bool {
    if usize::from(index) >= MAX_TASKS {
        return true;
    }
    let task = TaskIndex(index);
    if usize::from(index) >= done {
        return !has_bit(result.late, index)
            && same_anchor(result.state.anchor(task), state.anchor(task));
    }
    checked_task_obeys(
        watch,
        state,
        statuses[usize::from(index)],
        now_us,
        result,
        index,
    )
}

/// Tells whether `next_us` is the close time of task `index` after the check (SPH-PROC-052).
#[cfg(hax)]
fn next_is_close_of(
    watch: &Watch,
    state: &Watching,
    statuses: &[TaskStatus; MAX_TASKS],
    now_us: u64,
    next_us: u64,
    index: u8,
) -> bool {
    if usize::from(index) >= MAX_TASKS {
        return false;
    }
    let task = TaskIndex(index);
    same_time(
        closes_at(
            watch.window(task),
            state.anchor(task),
            statuses[usize::from(index)],
            now_us,
        ),
        Some(next_us),
    )
}

/// Gives the state of each watched task with the task state query (SPH-KRN-081). An unwatched task
/// keeps a running state of generation 0, which [`tick`] does not read.
fn statuses<S: Sys>(sys: &S, watch: &Watch) -> [TaskStatus; MAX_TASKS] {
    let mut statuses = [TaskStatus {
        stopped: false,
        generation: 0,
    }; MAX_TASKS];
    for (index, slot) in statuses.iter_mut().enumerate() {
        let Ok(index) = u8::try_from(index) else {
            continue;
        };
        let task = TaskIndex(index);
        if watch.window(task).is_some() {
            *slot = sys.task_state(task);
        }
    }
    statuses
}

/// Reports a fault of each task of `late` (SPH-KRN-080).
fn report_late<S: Sys>(sys: &S, late: TaskMask) {
    for index in 0..u8::try_from(MAX_TASKS).unwrap_or(0) {
        let task = TaskIndex(index);
        if late & task.bit() != 0 {
            sys.report_fault(task);
        }
    }
}

/// Applies one receive of the watchdog task: a check-in request of a task, or the post of the
/// supervisor. It replies to each request at once (SPH-SUP-021), and reports an early check-in
/// (SPH-SUP-022).
fn take_check_in<S: Sys>(
    sys: &S,
    watch: &Watch,
    state: &Watching,
    received: &Received,
) -> Watching {
    let now_us = sys.now_us();
    if let Received::Request(request) = received {
        let _ = sys.reply(request.sender, CODE_DONE, &[]);
        let task = request.sender.index;
        let (next, verdict) = check_in(watch, state, task, request.sender.generation, now_us);
        if verdict == Verdict::Early {
            sys.report_fault(task);
        }
        return next;
    }
    let Received::Notified(bits) = received else {
        return *state;
    };
    if bits & watch.check_in_bit == 0 {
        return *state;
    }
    let (next, verdict) = check_in(watch, state, watch.supervisor, 0, now_us);
    if verdict == Verdict::Early {
        sys.report_fault(watch.supervisor);
    }
    next
}

/// Runs the watchdog task (SPH-SUP-024). It arms `watchdog`, then takes check-ins, checks the
/// windows, reports each task outside its window, and services `watchdog` at the service period
/// while no watched safety task has left its window.
pub fn run<S: Sys, W: Watchdog>(
    sys: &S,
    mut timer: Timer<S>,
    watch: &Watch,
    watchdog: &mut W,
    service: Service,
) -> ! {
    watchdog.arm(service.timeout_us, service.earliest_us);
    let period_us = u64::from(service.period_us);
    let mut next_service_us = sys.now_us().saturating_add(period_us);
    let mut state = Watching::START;
    let mut wake_us = next_service_us;
    // HA-ALLOW(HA-BOUNDED-LOOP): each iteration waits in a receive for a check-in or the timer.
    loop {
        timer.arm(wake_us);
        let received = sys.recv(timer.bit() | watch.check_in_bit, true);
        state = take_check_in(sys, watch, &state, &received);
        let now_us = sys.now_us();
        let checked = tick(watch, &state, &statuses(sys, watch), now_us);
        state = checked.state;
        report_late(sys, checked.late);
        let due = now_us >= next_service_us;
        if due && !state.failed {
            watchdog.service();
            next_service_us = now_us.saturating_add(period_us);
        }
        wake_us = next_service_us;
        if let Some(closes) = checked.next_us {
            wake_us = wake_us.min(closes);
        }
    }
}

#[cfg(kani)]
mod proofs;
