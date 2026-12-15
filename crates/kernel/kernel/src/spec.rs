// @relation(SPH-PROC-059, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The properties of the step function that F* proves (SPH-PROC-059). The hax frontend extracts
//! this module only; a build of the kernel holds none of it.
//!
//! The predicates read an `Option` with a match and compare each field on its own, because the F\*
//! library of the hax pin states `is_some` in one direction only, and F\* reads no derived
//! equality of a type that holds an array. They state each task mask task by task with
//! `task_has_bit`, whose F\* lemmas give the bit rules of the mask operations. The quantifiers of
//! hax take a closure; only hax builds this module.
//!
//! The wait rule of the kernel state is the opaque predicate [`holds`] of the configuration, the
//! wait states, the running task and the task states. A phase that changes no other part keeps it
//! with no proof step. A phase that moves a task calls one F\* lemma after [`holds`], and each lemma
//! proves its rule one task at a time, so that each solver query holds the bits of one task.
#![cfg(hax)]

use crate::config::Config;
use crate::event::Outcome;
use crate::kernel::Kernel;
use crate::state::{TaskState, Waits};
use hax_lib::Prop;
use hs_sophron_task::{MAX_TASKS, TaskIndex, TaskMask, task_has_bit};

/// Tells whether the kernel is halted.
pub(crate) fn is_halted<const N: usize>(kernel: &Kernel<N>) -> bool {
    let Some(_) = kernel.halted else {
        return false;
    };
    true
}

/// Tells whether an outcome is [`Outcome::SAFE`], field by field.
pub(crate) fn is_safe(outcome: &Outcome) -> bool {
    let (None, None, None, None) = (
        outcome.run,
        outcome.result,
        outcome.transfer,
        outcome.alarm_us,
    ) else {
        return false;
    };
    outcome.safe_state && outcome.masked_irqs == u32::MAX && outcome.reset == 0
}

/// Tells whether a step from `before` to `after` that gave `outcome` obeys the safe state rules of
/// SPH-PROC-059: a halted kernel stays halted, the outcome commands the safe state exactly when the
/// kernel is halted after the step, and the outcome is then [`Outcome::SAFE`].
pub(crate) fn obeys_safe_state<const N: usize>(
    before: &Kernel<N>,
    after: &Kernel<N>,
    outcome: &Outcome,
) -> bool {
    let halted = is_halted(after);
    if is_halted(before) && !halted {
        return false;
    }
    if halted {
        return is_safe(outcome);
    }
    !outcome.safe_state
}

/// Gives the state of task `task` in a task array, or `None` outside the array.
pub(crate) fn task_at<const N: usize>(tasks: &[TaskState; N], task: u8) -> Option<TaskState> {
    let Some(state) = tasks.get(usize::from(task)) else {
        return None;
    };
    Some(*state)
}

/// Gives the receiver of the last request of task `task`: the only receiver whose `queued` and
/// `serving` masks can hold the task.
pub(crate) fn peer_of<const N: usize>(tasks: &[TaskState; N], task: u8) -> u8 {
    let Some(state) = task_at(tasks, task) else {
        return 0;
    };
    state.outgoing.to.0
}

/// Gives the state that [`Kernel::task`] reads for task `index`: the state of a task of the
/// configuration, or `None`.
pub(crate) fn task_of<const N: usize>(kernel: &Kernel<N>, index: TaskIndex) -> Option<TaskState> {
    if index.0 >= kernel.config.task_count {
        return None;
    }
    task_at(&kernel.tasks, index.0)
}

/// Tells whether [`Kernel::set_task`] of `state` for task `index` moved the kernel from `before`
/// to `after`: it changed the state of that task when the task is in the configuration and in the
/// array, and changed nothing else.
pub(crate) fn task_set<const N: usize>(
    before: &Kernel<N>,
    after: &Kernel<N>,
    index: TaskIndex,
    state: TaskState,
) -> Prop {
    let stored = index.0 < before.config.task_count && usize::from(index.0) < N;
    hax_lib::prop::constructors::eq(after.config, before.config)
        & hax_lib::prop::constructors::eq(after.waits, before.waits)
        & hax_lib::prop::constructors::eq(after.running, before.running)
        & hax_lib::prop::constructors::eq(after.halted, before.halted)
        // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
        & hax_lib::forall(|task: u8| {
            let expected = if stored && task == index.0 {
                Some(state)
            } else {
                task_at(&before.tasks, task)
            };
            hax_lib::prop::constructors::eq(task_at(&after.tasks, task), expected)
        })
}

/// Tells whether a store of `state` for task `index` keeps the peer of each task: the state names
/// the receiver that the stored task named. The lemma after it gives the peers after
/// [`Kernel::set_task`].
#[hax_lib::fstar::after(
    r#"
let lemma_task_set_peers (v_N: usize) (before after: t_Kernel v_N) (index: Hs_sophron_task.Abi.t_TaskIndex)
    (state: t_TaskState)
    : Lemma
      (requires task_set v_N before after index state /\ keeps_peer v_N before index state)
      (ensures
        after.f_config == before.f_config /\ after.f_waits == before.f_waits /\
        after.f_running == before.f_running /\ after.f_halted == before.f_halted /\
        (forall (t: u8). peer_of v_N after.f_tasks t == peer_of v_N before.f_tasks t)) =
  let peers (t: u8) : Lemma (peer_of v_N after.f_tasks t == peer_of v_N before.f_tasks t) = () in
  Classical.forall_intro peers
"#
)]
pub(crate) fn keeps_peer<const N: usize>(
    kernel: &Kernel<N>,
    index: TaskIndex,
    state: TaskState,
) -> bool {
    let Some(old) = task_of(kernel, index) else {
        return true;
    };
    old.outgoing.to == state.outgoing.to
}

/// Tells whether the bit of task `task` in `after` is its bit in `before`, cleared when `cleared`.
fn bit_after(before: TaskMask, after: TaskMask, task: u8, cleared: bool) -> bool {
    task_has_bit(after, task) == (task_has_bit(before, task) && !cleared)
}

/// Tells whether the bit of task `task` in `after` is its bit in `before`, set when `added`.
fn bit_added(before: TaskMask, after: TaskMask, task: u8, added: bool) -> bool {
    task_has_bit(after, task) == (task_has_bit(before, task) || added)
}

/// Tells whether the four masks of `after` are those of `before` with task `task` removed.
pub(crate) fn masks_cleared<const N: usize>(
    before: &Waits<N>,
    after: &Waits<N>,
    task: u8,
    other: u8,
) -> bool {
    let is_task = other == task;
    bit_after(before.runnable, after.runnable, other, is_task)
        && bit_after(before.receiving, after.receiving, other, is_task)
        && bit_after(before.accepting, after.accepting, other, is_task)
        && bit_after(before.stopped, after.stopped, other, is_task)
}

/// Tells whether the `queued` and `serving` masks of `receiver` in `after` are those of `before`,
/// with task `task` removed when `receiver` is `peer`.
pub(crate) fn queues_cleared<const N: usize>(
    before: &Waits<N>,
    after: &Waits<N>,
    task: u8,
    peer: u8,
    receiver: u8,
    other: u8,
) -> bool {
    let at = TaskIndex(receiver);
    let hit = other == task && receiver == peer;
    bit_after(before.queued_to(at), after.queued_to(at), other, hit)
        && bit_after(before.served_by(at), after.served_by(at), other, hit)
}

/// Tells whether `after` is `before` with task `task` removed from each wait state that
/// [`Waits::clear`] changes: the four masks, and the `queued` and `serving` masks of `peer`.
pub(crate) fn cleared<const N: usize>(
    before: &Waits<N>,
    after: &Waits<N>,
    task: TaskIndex,
    peer: TaskIndex,
) -> Prop {
    // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
    hax_lib::forall(|other: u8| masks_cleared(before, after, task.0, other))
        // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
        & hax_lib::forall(|receiver: u8| {
            // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
            hax_lib::forall(|other: u8| queues_cleared(before, after, task.0, peer.0, receiver, other))
        })
}

/// The wait state that [`placed`] adds a task to.
pub(crate) const RUNNABLE: u8 = 0;
/// See [`RUNNABLE`].
pub(crate) const RECEIVING: u8 = 1;
/// See [`RUNNABLE`].
pub(crate) const STOPPED: u8 = 2;
/// See [`RUNNABLE`].
pub(crate) const QUEUED: u8 = 3;
/// See [`RUNNABLE`].
pub(crate) const SERVING: u8 = 4;

/// Tells whether the four masks of `after` are those of `between`, with task `task` added to the
/// mask of `place`, and to `accepting` too when `accept` and `place` is [`RECEIVING`].
pub(crate) fn masks_placed<const N: usize>(
    between: &Waits<N>,
    after: &Waits<N>,
    task: u8,
    place: u8,
    accept: bool,
    other: u8,
) -> bool {
    let is_task = other == task;
    let receives = is_task && place == RECEIVING;
    bit_added(
        between.runnable,
        after.runnable,
        other,
        is_task && place == RUNNABLE,
    ) && bit_added(between.receiving, after.receiving, other, receives)
        && bit_added(
            between.accepting,
            after.accepting,
            other,
            receives && accept,
        )
        && bit_added(
            between.stopped,
            after.stopped,
            other,
            is_task && place == STOPPED,
        )
}

/// Tells whether the `queued` and `serving` masks of `receiver` in `after` are those of `between`,
/// with task `task` added to the mask of `peer` that `place` names.
pub(crate) fn queues_placed<const N: usize>(
    between: &Waits<N>,
    after: &Waits<N>,
    task: u8,
    peer: u8,
    place: u8,
    receiver: u8,
    other: u8,
) -> bool {
    let at = TaskIndex(receiver);
    let hit = other == task && receiver == peer;
    bit_added(
        between.queued_to(at),
        after.queued_to(at),
        other,
        hit && place == QUEUED,
    ) && bit_added(
        between.served_by(at),
        after.served_by(at),
        other,
        hit && place == SERVING,
    )
}

/// Tells whether `after` is `between` with task `task` added to one wait state: `place` names it,
/// and `peer` is the receiver of a [`QUEUED`] or a [`SERVING`] task. Each other bit is the bit of
/// `between`. The predicate is opaque; the lemmas after it introduce and use it.
#[hax_lib::fstar::before(r#"[@@ "opaque_to_smt"]"#)]
#[hax_lib::fstar::after(
    r#"
let lemma_placed_intro (v_N: usize) (between after: t_Waits v_N) (task: Hs_sophron_task.Abi.t_TaskIndex)
    (peer place: u8) (accept: bool)
    : Lemma
      (requires
        (forall (o: u8). masks_placed v_N between after task._0 place accept o) /\
        (forall (rr o: u8). queues_placed v_N between after task._0 peer place rr o))
      (ensures placed v_N between after task peer place accept) =
  reveal_opaque (`%placed) (placed v_N between after task peer place accept)

let lemma_placed_masks (v_N: usize) (between after: t_Waits v_N) (task: Hs_sophron_task.Abi.t_TaskIndex)
    (peer place: u8) (accept: bool) (o: u8)
    : Lemma (requires placed v_N between after task peer place accept)
      (ensures masks_placed v_N between after task._0 place accept o) =
  reveal_opaque (`%placed) (placed v_N between after task peer place accept)

let lemma_placed_queues (v_N: usize) (between after: t_Waits v_N) (task: Hs_sophron_task.Abi.t_TaskIndex)
    (peer place: u8) (accept: bool) (rr o: u8)
    : Lemma (requires placed v_N between after task peer place accept)
      (ensures queues_placed v_N between after task._0 peer place rr o) =
  reveal_opaque (`%placed) (placed v_N between after task peer place accept)
"#
)]
pub(crate) fn placed<const N: usize>(
    between: &Waits<N>,
    after: &Waits<N>,
    task: TaskIndex,
    peer: u8,
    place: u8,
    accept: bool,
) -> Prop {
    // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
    hax_lib::forall(|other: u8| masks_placed(between, after, task.0, place, accept, other))
        // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
        & hax_lib::forall(|receiver: u8| {
            // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
            hax_lib::forall(|other: u8| {
                queues_placed(between, after, task.0, peer, place, receiver, other)
            })
        })
}

/// Gives the mask of receiver `receiver` in an array of masks, or 0 outside the array.
pub(crate) fn mask_at<const N: usize>(masks: &[TaskMask; N], receiver: u8) -> TaskMask {
    let Some(mask) = masks.get(usize::from(receiver)) else {
        return 0;
    };
    *mask
}

/// Tells whether `after` is `before` with task `task` added to the mask of `receiver`, when the
/// receiver is in the array and the task has a bit (the contract of [`Waits::add`]). The lemma after it proves the
/// contract for an index store of the mask with the task bit set.
#[hax_lib::fstar::after(
    r#"
let lemma_mask_at (v_N: usize) (masks: t_Array u32 v_N) (at: u8)
    : Lemma (mask_at v_N masks at == (if v at < v v_N then Seq.index masks (v at) else mk_u32 0)) = ()

let lemma_added_update (v_N: usize) (masks: t_Array u32 v_N) (receiver task: Hs_sophron_task.Abi.t_TaskIndex)
    : Lemma
      (requires v receiver._0 < v v_N)
      (ensures
        added v_N masks
          (Rust_primitives.Hax.Monomorphized_update_at.update_at_usize masks (sz (v receiver._0))
            ((masks.[ sz (v receiver._0) ] <: u32) |. Hs_sophron_task.Abi.impl_TaskIndex__bit task))
          receiver task) =
  let after : t_Array u32 v_N =
    Rust_primitives.Hax.Monomorphized_update_at.update_at_usize masks (sz (v receiver._0))
      ((masks.[ sz (v receiver._0) ] <: u32) |. Hs_sophron_task.Abi.impl_TaskIndex__bit task) in
  let bit = Hs_sophron_task.Abi.impl_TaskIndex__bit task in
  let one (at o: u8) : Lemma (bit_added (mask_at v_N masks at) (mask_at v_N after at) o
      (v receiver._0 < v v_N && v task._0 < 32 && at = receiver._0 && o = task._0)) =
    lemma_mask_at v_N masks at;
    lemma_mask_at v_N after at;
    Hs_sophron_task.Abi.lemma_task_has_bit_own task._0 o;
    if v at >= v v_N then ()
    else if v at = v receiver._0 then begin
      Seq.lemma_index_upd1 masks (v receiver._0) ((masks.[ sz (v receiver._0) ] <: u32) |. bit);
      assert (mask_at v_N after at == (mask_at v_N masks at |. bit));
      if v o < 32 then Hs_sophron_task.Abi.lemma_task_has_bit_or (mask_at v_N masks at) bit o
      else begin
        Hs_sophron_task.Abi.lemma_task_has_bit_high (mask_at v_N masks at) o;
        Hs_sophron_task.Abi.lemma_task_has_bit_high (mask_at v_N after at) o
      end
    end else begin
      Seq.lemma_index_upd2 masks (v receiver._0) ((masks.[ sz (v receiver._0) ] <: u32) |. bit) (v at);
      assert (mask_at v_N after at == mask_at v_N masks at)
    end
  in
  Classical.forall_intro_2 one

let lemma_added_same (v_N: usize) (masks: t_Array u32 v_N) (receiver task: Hs_sophron_task.Abi.t_TaskIndex)
    : Lemma (requires v receiver._0 >= v v_N) (ensures added v_N masks masks receiver task) = ()
"#
)]
pub(crate) fn added<const N: usize>(
    before: &[TaskMask; N],
    after: &[TaskMask; N],
    receiver: TaskIndex,
    task: TaskIndex,
) -> Prop {
    let inside = usize::from(receiver.0) < N && usize::from(task.0) < MAX_TASKS;
    // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
    hax_lib::forall(|at: u8| {
        // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
        hax_lib::forall(|other: u8| {
            let hit = inside && at == receiver.0 && other == task.0;
            bit_added(mask_at(before, at), mask_at(after, at), other, hit)
        })
    })
}

/// Tells whether `found` is the task of the lowest set bit of `mask` among the tasks below
/// `done`, or `None` when no task below `done` has its bit set (SPH-KRN-004).
pub(crate) fn picks_below<const N: usize>(
    kernel: &Kernel<N>,
    mask: TaskMask,
    found: Option<TaskIndex>,
    done: u8,
) -> Prop {
    let Some(task) = found else {
        // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
        return hax_lib::forall(|other: u8| {
            hax_lib::implies(other < done, !task_has_bit(mask, other))
        });
    };
    Prop::from(task.0 < done && task.0 < kernel.config.task_count && task_has_bit(mask, task.0))
        // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
        & hax_lib::forall(|other: u8| hax_lib::implies(other < task.0, !task_has_bit(mask, other)))
}

/// Tells whether [`Kernel::highest`] gave the task of the configuration with the lowest set bit
/// of `mask`, or `None` when the mask holds no task of the configuration.
pub(crate) fn picks<const N: usize>(
    kernel: &Kernel<N>,
    mask: TaskMask,
    found: Option<TaskIndex>,
) -> Prop {
    picks_below(kernel, mask, found, kernel.config.task_count)
}

/// Tells whether exactly one of the two values is true.
fn one_of_two(first: bool, second: bool) -> bool {
    first != second
}

/// Tells whether exactly one of the three values is true.
fn one_of_three(first: bool, second: bool, third: bool) -> bool {
    if first {
        return !(second || third);
    }
    one_of_two(second, third)
}

/// Tells whether exactly one of the four values is true.
fn one_of_four(first: bool, second: bool, third: bool, fourth: bool) -> bool {
    if first {
        return !(second || third || fourth);
    }
    one_of_three(second, third, fourth)
}

/// Tells whether exactly one of the five values is true.
fn one_of_five(first: bool, second: bool, third: bool, fourth: bool, fifth: bool) -> bool {
    if first {
        return !(second || third || fourth || fifth);
    }
    one_of_four(second, third, fourth, fifth)
}

/// Tells whether task `task` obeys the wait rule at its peer (SPH-PROC-059): a task of the
/// configuration is in exactly one of `runnable`, `receiving`, `stopped`, the `queued` mask of its
/// peer and the `serving` mask of its peer; a task outside the configuration is in none of them;
/// and an accepting task is receiving.
pub(crate) fn waits_at_peer<const N: usize>(
    config: &Config<N>,
    waits: &Waits<N>,
    tasks: &[TaskState; N],
    task: u8,
) -> bool {
    let peer = TaskIndex(peer_of(tasks, task));
    let runnable = task_has_bit(waits.runnable, task);
    let receiving = task_has_bit(waits.receiving, task);
    let stopped = task_has_bit(waits.stopped, task);
    let queued = task_has_bit(waits.queued_to(peer), task);
    let serving = task_has_bit(waits.served_by(peer), task);
    let accepting = !task_has_bit(waits.accepting, task) || receiving;
    if task >= config.task_count {
        let none = !(runnable || receiving || stopped);
        return none && !(queued || serving) && accepting;
    }
    one_of_five(runnable, receiving, stopped, queued, serving) && accepting
}

/// Tells whether a task in the `queued` or the `serving` mask of receiver `receiver` names that
/// receiver in its request, so that it waits on no other receiver (SPH-PROC-059).
pub(crate) fn waits_on_peer<const N: usize>(
    waits: &Waits<N>,
    tasks: &[TaskState; N],
    receiver: u8,
    task: u8,
) -> bool {
    let at = TaskIndex(receiver);
    let waiting =
        task_has_bit(waits.queued_to(at), task) || task_has_bit(waits.served_by(at), task);
    !waiting || peer_of(tasks, task) == receiver
}

/// Tells whether the running task is a task of the configuration that is not stopped, or no task
/// runs.
pub(crate) fn running_ok<const N: usize>(
    config: &Config<N>,
    waits: &Waits<N>,
    running: Option<TaskIndex>,
) -> bool {
    let Some(running) = running else {
        return true;
    };
    running.0 < config.task_count && !task_has_bit(waits.stopped, running.0)
}

/// Tells whether a task that becomes the running task is a runnable task of the configuration, or
/// no task runs.
pub(crate) fn runs_runnable<const N: usize>(
    config: &Config<N>,
    waits: &Waits<N>,
    running: Option<TaskIndex>,
) -> bool {
    let Some(running) = running else {
        return true;
    };
    running.0 < config.task_count && task_has_bit(waits.runnable, running.0)
}

/// The wait rule of the kernel state (SPH-PROC-059): each task is in exactly one wait state at its
/// peer and waits on no other receiver, and the running task is not stopped. The predicate is
/// opaque; the lemmas after it give each rule that a phase needs.
#[hax_lib::fstar::before(r#"[@@ "opaque_to_smt"]"#)]
#[hax_lib::fstar::after(
    r#"
unfold let opt_task = Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex
unfold let config_t (v_N: usize) = Hs_sophron_kernel.Config.t_Config v_N
unfold let count_of (#v_N: usize) (c: config_t v_N) = c.Hs_sophron_kernel.Config.f_task_count
unfold let bit_of (t: Hs_sophron_task.Abi.t_TaskIndex) = Hs_sophron_task.Abi.impl_TaskIndex__bit t

let lemma_holds_at (v_N: usize) (c: config_t v_N) (w: t_Waits v_N) (r: opt_task)
    (ts: t_Array t_TaskState v_N) (t: u8)
    : Lemma (requires holds v_N c w r ts) (ensures waits_at_peer v_N c w ts t) =
  reveal_opaque (`%holds) (holds v_N c w r ts)

let lemma_holds_on (v_N: usize) (c: config_t v_N) (w: t_Waits v_N) (r: opt_task)
    (ts: t_Array t_TaskState v_N) (rr t: u8)
    : Lemma (requires holds v_N c w r ts) (ensures waits_on_peer v_N w ts rr t) =
  reveal_opaque (`%holds) (holds v_N c w r ts)

let lemma_holds_running (v_N: usize) (c: config_t v_N) (w: t_Waits v_N) (r: opt_task)
    (ts: t_Array t_TaskState v_N)
    : Lemma (requires holds v_N c w r ts) (ensures running_ok v_N c w r) =
  reveal_opaque (`%holds) (holds v_N c w r ts)

let lemma_holds_intro (v_N: usize) (c: config_t v_N) (w: t_Waits v_N) (r: opt_task)
    (ts: t_Array t_TaskState v_N)
    : Lemma
      (requires
        running_ok v_N c w r /\
        (forall (t: u8). waits_at_peer v_N c w ts t) /\
        (forall (rr t: u8). waits_on_peer v_N w ts rr t))
      (ensures holds v_N c w r ts) =
  reveal_opaque (`%holds) (holds v_N c w r ts)

/// A new task array that keeps the peer of each task keeps the rule.
let lemma_holds_tasks (v_N: usize) (c: config_t v_N) (w: t_Waits v_N) (r: opt_task)
    (ts ts': t_Array t_TaskState v_N)
    : Lemma
      (requires holds v_N c w r ts /\ (forall (t: u8). peer_of v_N ts' t == peer_of v_N ts t))
      (ensures holds v_N c w r ts') =
  let at (t: u8) : Lemma (waits_at_peer v_N c w ts' t) = lemma_holds_at v_N c w r ts t in
  let on (rr t: u8) : Lemma (waits_on_peer v_N w ts' rr t) = lemma_holds_on v_N c w r ts rr t in
  lemma_holds_running v_N c w r ts;
  Classical.forall_intro at;
  Classical.forall_intro_2 on;
  lemma_holds_intro v_N c w r ts'

/// A new running task that is a runnable task of the configuration, or no task, keeps the rule.
let lemma_holds_run (v_N: usize) (c: config_t v_N) (w: t_Waits v_N) (r r': opt_task)
    (ts: t_Array t_TaskState v_N)
    : Lemma (requires holds v_N c w r ts /\ runs_runnable v_N c w r') (ensures holds v_N c w r' ts) =
  let at (t: u8) : Lemma (waits_at_peer v_N c w ts t) = lemma_holds_at v_N c w r ts t in
  let on (rr t: u8) : Lemma (waits_on_peer v_N w ts rr t) = lemma_holds_on v_N c w r ts rr t in
  (match r' with
    | Core_models.Option.Option_Some run -> lemma_holds_at v_N c w r ts run._0
    | _ -> ());
  Classical.forall_intro at;
  Classical.forall_intro_2 on;
  lemma_holds_intro v_N c w r' ts

/// One task after a clear and a place of task `task`.
let lemma_place_at (v_N: usize) (c: config_t v_N) (w between w': t_Waits v_N) (r: opt_task)
    (ts ts': t_Array t_TaskState v_N) (task: Hs_sophron_task.Abi.t_TaskIndex) (place: u8)
    (accept: bool) (t: u8)
    : Lemma
      (requires
        holds v_N c w r ts /\
        v task._0 < v (count_of c) /\ v place <= 4 /\
        (t <> task._0 ==> peer_of v_N ts' t == peer_of v_N ts t) /\
        masks_cleared v_N w between task._0 t /\
        queues_cleared v_N w between task._0 (peer_of v_N ts task._0) (peer_of v_N ts' t) t /\
        masks_placed v_N between w' task._0 place accept t /\
        queues_placed v_N between w' task._0 (peer_of v_N ts' task._0) place (peer_of v_N ts' t) t)
      (ensures waits_at_peer v_N c w' ts' t) =
  lemma_holds_at v_N c w r ts t;
  lemma_holds_on v_N c w r ts (peer_of v_N ts' t) t

/// One receiver and one task after a clear and a place of task `task`.
let lemma_place_on (v_N: usize) (c: config_t v_N) (w between w': t_Waits v_N) (r: opt_task)
    (ts ts': t_Array t_TaskState v_N) (task: Hs_sophron_task.Abi.t_TaskIndex) (place: u8)
    (accept: bool) (rr t: u8)
    : Lemma
      (requires
        holds v_N c w r ts /\
        (t <> task._0 ==> peer_of v_N ts' t == peer_of v_N ts t) /\
        queues_cleared v_N w between task._0 (peer_of v_N ts task._0) rr t /\
        queues_placed v_N between w' task._0 (peer_of v_N ts' task._0) place rr t)
      (ensures waits_on_peer v_N w' ts' rr t) =
  lemma_holds_on v_N c w r ts rr t

/// The running task after a clear and a place of task `task`.
let lemma_place_running (v_N: usize) (c: config_t v_N) (w between w': t_Waits v_N) (r r': opt_task)
    (ts: t_Array t_TaskState v_N) (task: Hs_sophron_task.Abi.t_TaskIndex) (place: u8)
    (accept: bool)
    : Lemma
      (requires
        holds v_N c w r ts /\
        (r' == r \/ r' == Core_models.Option.Option_None) /\
        (place == mk_u8 2 ==> r' =!= Core_models.Option.Option_Some task) /\
        (forall (o: u8). masks_cleared v_N w between task._0 o) /\
        (forall (o: u8). masks_placed v_N between w' task._0 place accept o))
      (ensures running_ok v_N c w' r') =
  lemma_holds_running v_N c w r ts;
  match r' with
  | Core_models.Option.Option_Some run ->
    assert (masks_cleared v_N w between task._0 run._0);
    assert (masks_placed v_N between w' task._0 place accept run._0)
  | _ -> ()

/// Setting the bit of task `task` in `runnable` places it in [`RUNNABLE`].
let lemma_placed_runnable (v_N: usize) (between: t_Waits v_N) (task: Hs_sophron_task.Abi.t_TaskIndex)
    (peer: u8)
    : Lemma
      (requires v task._0 < 32)
      (ensures placed v_N between ({ between with f_runnable = between.f_runnable |. bit_of task })
        task peer (mk_u8 0) false) =
  let w' = { between with f_runnable = between.f_runnable |. bit_of task } in
  let m (o: u8) : Lemma (masks_placed v_N between w' task._0 (mk_u8 0) false o) =
    Hs_sophron_task.Abi.lemma_task_has_bit_own task._0 o;
    if v o < 32 then Hs_sophron_task.Abi.lemma_task_has_bit_or between.f_runnable (bit_of task) o
  in
  let q (rr o: u8) : Lemma (queues_placed v_N between w' task._0 peer (mk_u8 0) rr o) = () in
  Classical.forall_intro m;
  Classical.forall_intro_2 q;
  lemma_placed_intro v_N between w' task peer (mk_u8 0) false

/// Setting the bit of task `task` in `stopped` places it in [`STOPPED`].
let lemma_placed_stopped (v_N: usize) (between: t_Waits v_N) (task: Hs_sophron_task.Abi.t_TaskIndex)
    (peer: u8)
    : Lemma
      (requires v task._0 < 32)
      (ensures placed v_N between ({ between with f_stopped = between.f_stopped |. bit_of task })
        task peer (mk_u8 2) false) =
  let w' = { between with f_stopped = between.f_stopped |. bit_of task } in
  let m (o: u8) : Lemma (masks_placed v_N between w' task._0 (mk_u8 2) false o) =
    Hs_sophron_task.Abi.lemma_task_has_bit_own task._0 o;
    if v o < 32 then Hs_sophron_task.Abi.lemma_task_has_bit_or between.f_stopped (bit_of task) o
  in
  let q (rr o: u8) : Lemma (queues_placed v_N between w' task._0 peer (mk_u8 2) rr o) = () in
  Classical.forall_intro m;
  Classical.forall_intro_2 q;
  lemma_placed_intro v_N between w' task peer (mk_u8 2) false

/// Setting the bit of task `task` in `receiving`, and in `accepting` when `accept`, places it in
/// [`RECEIVING`].
let lemma_placed_receiving (v_N: usize) (between: t_Waits v_N)
    (task: Hs_sophron_task.Abi.t_TaskIndex) (peer: u8) (accept: bool)
    : Lemma
      (requires v task._0 < 32)
      (ensures
        (let w1 = { between with f_receiving = between.f_receiving |. bit_of task } in
         let w' = if accept then { w1 with f_accepting = w1.f_accepting |. bit_of task } else w1 in
         placed v_N between w' task peer (mk_u8 1) accept)) =
  let w1 = { between with f_receiving = between.f_receiving |. bit_of task } in
  let w' = if accept then { w1 with f_accepting = w1.f_accepting |. bit_of task } else w1 in
  let m (o: u8) : Lemma (masks_placed v_N between w' task._0 (mk_u8 1) accept o) =
    Hs_sophron_task.Abi.lemma_task_has_bit_own task._0 o;
    if v o < 32 then begin
      Hs_sophron_task.Abi.lemma_task_has_bit_or between.f_receiving (bit_of task) o;
      Hs_sophron_task.Abi.lemma_task_has_bit_or between.f_accepting (bit_of task) o
    end
  in
  let q (rr o: u8) : Lemma (queues_placed v_N between w' task._0 peer (mk_u8 1) rr o) = () in
  Classical.forall_intro m;
  Classical.forall_intro_2 q;
  lemma_placed_intro v_N between w' task peer (mk_u8 1) accept

/// Adding task `task` to the `queued` mask of `peer` places it in [`QUEUED`].
let lemma_placed_queued (v_N: usize) (between w': t_Waits v_N)
    (task: Hs_sophron_task.Abi.t_TaskIndex) (peer: u8)
    : Lemma
      (requires
        v task._0 < 32 /\ v peer < v v_N /\
        w'.f_runnable == between.f_runnable /\ w'.f_receiving == between.f_receiving /\
        w'.f_accepting == between.f_accepting /\ w'.f_stopped == between.f_stopped /\
        w'.f_serving == between.f_serving /\
        added v_N between.f_queued w'.f_queued (Hs_sophron_task.Abi.TaskIndex peer) task)
      (ensures placed v_N between w' task peer (mk_u8 3) false) =
  let m (o: u8) : Lemma (masks_placed v_N between w' task._0 (mk_u8 3) false o) = () in
  let q (rr o: u8) : Lemma (queues_placed v_N between w' task._0 peer (mk_u8 3) rr o) =
    let at = Hs_sophron_task.Abi.TaskIndex rr in
    let hit = v peer < v v_N && v task._0 < 32 && rr = peer && o = task._0 in
    assert (impl_1__queued_to v_N between at == mask_at v_N between.f_queued rr);
    assert (impl_1__queued_to v_N w' at == mask_at v_N w'.f_queued rr);
    assert (bit_added (mask_at v_N between.f_queued rr) (mask_at v_N w'.f_queued rr) o hit);
    assert (bit_added (impl_1__queued_to v_N between at) (impl_1__queued_to v_N w' at) o
      (o = task._0 && rr = peer))
  in
  Classical.forall_intro m;
  Classical.forall_intro_2 q;
  lemma_placed_intro v_N between w' task peer (mk_u8 3) false

/// Adding task `task` to the `serving` mask of `peer` places it in [`SERVING`].
let lemma_placed_serving (v_N: usize) (between w': t_Waits v_N)
    (task: Hs_sophron_task.Abi.t_TaskIndex) (peer: u8)
    : Lemma
      (requires
        v task._0 < 32 /\ v peer < v v_N /\
        w'.f_runnable == between.f_runnable /\ w'.f_receiving == between.f_receiving /\
        w'.f_accepting == between.f_accepting /\ w'.f_stopped == between.f_stopped /\
        w'.f_queued == between.f_queued /\
        added v_N between.f_serving w'.f_serving (Hs_sophron_task.Abi.TaskIndex peer) task)
      (ensures placed v_N between w' task peer (mk_u8 4) false) =
  let m (o: u8) : Lemma (masks_placed v_N between w' task._0 (mk_u8 4) false o) = () in
  let q (rr o: u8) : Lemma (queues_placed v_N between w' task._0 peer (mk_u8 4) rr o) =
    let at = Hs_sophron_task.Abi.TaskIndex rr in
    let hit = v peer < v v_N && v task._0 < 32 && rr = peer && o = task._0 in
    assert (impl_1__served_by v_N between at == mask_at v_N between.f_serving rr);
    assert (impl_1__served_by v_N w' at == mask_at v_N w'.f_serving rr);
    assert (bit_added (mask_at v_N between.f_serving rr) (mask_at v_N w'.f_serving rr) o hit);
    assert (bit_added (impl_1__served_by v_N between at) (impl_1__served_by v_N w' at) o
      (o = task._0 && rr = peer))
  in
  Classical.forall_intro m;
  Classical.forall_intro_2 q;
  lemma_placed_intro v_N between w' task peer (mk_u8 4) false

/// One task after a restart of the stopped task `task`, which may name a new peer.
let lemma_restart_at (v_N: usize) (c: config_t v_N) (w w': t_Waits v_N) (r: opt_task)
    (ts ts': t_Array t_TaskState v_N) (task: Hs_sophron_task.Abi.t_TaskIndex) (t: u8)
    : Lemma
      (requires
        holds v_N c w r ts /\
        v task._0 < v (count_of c) /\ v task._0 < 32 /\ Hs_sophron_task.Abi.task_has_bit w.f_stopped task._0 /\
        (t <> task._0 ==> peer_of v_N ts' t == peer_of v_N ts t) /\
        w' == { w with f_stopped = w.f_stopped &. (~.(bit_of task));
                       f_runnable = w.f_runnable |. bit_of task })
      (ensures waits_at_peer v_N c w' ts' t) =
  lemma_holds_at v_N c w r ts t;
  lemma_holds_on v_N c w r ts (peer_of v_N ts' t) t;
  if v t < 32 then begin
    Hs_sophron_task.Abi.lemma_task_has_bit_own task._0 t;
    Hs_sophron_task.Abi.lemma_task_has_bit_not (bit_of task) t;
    Hs_sophron_task.Abi.lemma_task_has_bit_and w.f_stopped (~.(bit_of task)) t;
    Hs_sophron_task.Abi.lemma_task_has_bit_or w.f_runnable (bit_of task) t
  end

/// One receiver and one task after a restart of the stopped task `task`.
let lemma_restart_on (v_N: usize) (c: config_t v_N) (w w': t_Waits v_N) (r: opt_task)
    (ts ts': t_Array t_TaskState v_N) (task: Hs_sophron_task.Abi.t_TaskIndex) (rr t: u8)
    : Lemma
      (requires
        holds v_N c w r ts /\
        v task._0 < v (count_of c) /\ Hs_sophron_task.Abi.task_has_bit w.f_stopped task._0 /\
        (t <> task._0 ==> peer_of v_N ts' t == peer_of v_N ts t) /\
        w'.f_queued == w.f_queued /\ w'.f_serving == w.f_serving)
      (ensures waits_on_peer v_N w' ts' rr t) =
  lemma_holds_on v_N c w r ts rr t;
  lemma_holds_at v_N c w r ts task._0;
  lemma_holds_on v_N c w r ts rr task._0

/// A restart of a stopped task of the configuration, which may give it a new peer, keeps the rule
/// (SPH-PROC-059).
let lemma_holds_restart (v_N: usize) (c: config_t v_N) (w w': t_Waits v_N) (r: opt_task)
    (ts ts': t_Array t_TaskState v_N) (task: Hs_sophron_task.Abi.t_TaskIndex)
    : Lemma
      (requires
        holds v_N c w r ts /\
        v task._0 < v (count_of c) /\ v task._0 < 32 /\ Hs_sophron_task.Abi.task_has_bit w.f_stopped task._0 /\
        (forall (t: u8). t <> task._0 ==> peer_of v_N ts' t == peer_of v_N ts t) /\
        w' == { w with f_stopped = w.f_stopped &. (~.(bit_of task));
                       f_runnable = w.f_runnable |. bit_of task })
      (ensures holds v_N c w' r ts') =
  let at (t: u8) : Lemma (waits_at_peer v_N c w' ts' t) =
    lemma_restart_at v_N c w w' r ts ts' task t
  in
  let on (rr t: u8) : Lemma (waits_on_peer v_N w' ts' rr t) =
    lemma_restart_on v_N c w w' r ts ts' task rr t
  in
  lemma_holds_running v_N c w r ts;
  (match r with
    | Core_models.Option.Option_Some run ->
      if v run._0 < 32 then begin
        Hs_sophron_task.Abi.lemma_task_has_bit_own task._0 run._0;
        Hs_sophron_task.Abi.lemma_task_has_bit_not (bit_of task) run._0;
        Hs_sophron_task.Abi.lemma_task_has_bit_and w.f_stopped (~.(bit_of task)) run._0
      end
    | _ -> ());
  Classical.forall_intro at;
  Classical.forall_intro_2 on;
  lemma_holds_intro v_N c w' r ts'

/// A task moved to one wait state, after a clear from its peer, keeps the rule (SPH-PROC-059).
/// The move may give the task a new peer, and may stop the running task.
let lemma_holds_place (v_N: usize) (c: config_t v_N) (w between w': t_Waits v_N) (r r': opt_task)
    (ts ts': t_Array t_TaskState v_N) (task: Hs_sophron_task.Abi.t_TaskIndex) (place: u8)
    (accept: bool)
    : Lemma
      (requires
        holds v_N c w r ts /\
        v task._0 < v (count_of c) /\ v place <= 4 /\
        (forall (t: u8). t <> task._0 ==> peer_of v_N ts' t == peer_of v_N ts t) /\
        cleared v_N w between task (Hs_sophron_task.Abi.TaskIndex (peer_of v_N ts task._0)) /\
        placed v_N between w' task (peer_of v_N ts' task._0) place accept /\
        (r' == r \/ r' == Core_models.Option.Option_None) /\
        (place == mk_u8 2 ==> r' =!= Core_models.Option.Option_Some task))
      (ensures holds v_N c w' r' ts') =
  let peer' = peer_of v_N ts' task._0 in
  let at (t: u8) : Lemma (waits_at_peer v_N c w' ts' t) =
    lemma_placed_masks v_N between w' task peer' place accept t;
    lemma_placed_queues v_N between w' task peer' place accept (peer_of v_N ts' t) t;
    lemma_place_at v_N c w between w' r ts ts' task place accept t
  in
  let on (rr t: u8) : Lemma (waits_on_peer v_N w' ts' rr t) =
    lemma_placed_queues v_N between w' task peer' place accept rr t;
    lemma_place_on v_N c w between w' r ts ts' task place accept rr t
  in
  let masks (o: u8) : Lemma (masks_placed v_N between w' task._0 place accept o) =
    lemma_placed_masks v_N between w' task peer' place accept o
  in
  Classical.forall_intro masks;
  lemma_place_running v_N c w between w' r r' ts task place accept;
  Classical.forall_intro at;
  Classical.forall_intro_2 on;
  lemma_holds_intro v_N c w' r' ts'
"#
)]
pub(crate) fn holds<const N: usize>(
    config: &Config<N>,
    waits: &Waits<N>,
    running: Option<TaskIndex>,
    tasks: &[TaskState; N],
) -> Prop {
    // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
    hax_lib::forall(|task: u8| waits_at_peer(config, waits, tasks, task))
        // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
        & hax_lib::forall(|receiver: u8| {
            // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
            hax_lib::forall(|task: u8| waits_on_peer(waits, tasks, receiver, task))
        })
        & Prop::from(running_ok(config, waits, running))
}

/// The invariant of the kernel state that each phase of the step keeps (SPH-PROC-059): the
/// configuration has a valid task count and no send permission outside it, and the state obeys the
/// wait rule [`holds`].
#[hax_lib::fstar::before(r#"[@@ "opaque_to_smt"]"#)]
#[hax_lib::fstar::after(
    r#"
let lemma_inv_parts (v_N: usize) (k: t_Kernel v_N)
    : Lemma (inv v_N k <==>
      (Hs_sophron_kernel.Config.count_ok v_N k.f_config /\ Hs_sophron_kernel.Config.sends_ok v_N k.f_config /\
       holds v_N k.f_config k.f_waits k.f_running k.f_tasks)) =
  reveal_opaque (`%inv) (inv v_N k)

/// The parts of the invariant, for a kernel state that obeys it.
let lemma_inv_elim (v_N: usize) (k: t_Kernel v_N)
    : Lemma (requires inv v_N k)
      (ensures Hs_sophron_kernel.Config.count_ok v_N k.f_config /\ Hs_sophron_kernel.Config.sends_ok v_N k.f_config /\
               holds v_N k.f_config k.f_waits k.f_running k.f_tasks) =
  lemma_inv_parts v_N k

/// A kernel state whose configuration, wait states, running task and task states are those of a
/// state that obeys the invariant obeys it too.
let lemma_inv_same (v_N: usize) (k k': t_Kernel v_N)
    : Lemma (requires
        k'.f_config == k.f_config /\ k'.f_waits == k.f_waits /\
        k'.f_running == k.f_running /\ k'.f_tasks == k.f_tasks)
      (ensures inv v_N k ==> inv v_N k') =
  lemma_inv_parts v_N k;
  lemma_inv_parts v_N k'

/// The boot state of an accepted configuration obeys the invariant: each task of the
/// configuration is runnable and in no other wait state, a task outside it is in none, and no task
/// runs (SPH-KRN-011).
let lemma_boot_inv (v_N: usize) (k: t_Kernel v_N)
    : Lemma
      (requires
        Hs_sophron_kernel.Config.count_ok v_N k.f_config /\
        Hs_sophron_kernel.Config.sends_ok v_N k.f_config /\
        Hs_sophron_kernel.Config.mask_holds k.f_waits.f_runnable
          k.f_config.Hs_sophron_kernel.Config.f_task_count /\
        k.f_waits.f_receiving == mk_u32 0 /\ k.f_waits.f_accepting == mk_u32 0 /\
        k.f_waits.f_stopped == mk_u32 0 /\
        k.f_waits.f_queued == Rust_primitives.Hax.repeat (mk_u32 0) v_N /\
        k.f_waits.f_serving == Rust_primitives.Hax.repeat (mk_u32 0) v_N /\
        k.f_running == Core_models.Option.Option_None)
      (ensures inv v_N k) =
  Hs_sophron_kernel.Config.lemma_count_ok v_N k.f_config;
  let zero (rr: u8) : Lemma
      (impl_1__queued_to v_N k.f_waits (Hs_sophron_task.Abi.TaskIndex rr) == mk_u32 0 /\
       impl_1__served_by v_N k.f_waits (Hs_sophron_task.Abi.TaskIndex rr) == mk_u32 0) =
    if v rr < v v_N then Seq.lemma_index_create (v v_N) (mk_u32 0) (v rr)
  in
  Classical.forall_intro zero;
  let at (t: u8) : Lemma (waits_at_peer v_N k.f_config k.f_waits k.f_tasks t) =
    zero (peer_of v_N k.f_tasks t);
    Hs_sophron_task.Abi.lemma_task_has_bit_zero t;
    assert (Hs_sophron_task.Abi.task_has_bit k.f_waits.f_runnable t ==
      (v t < v k.f_config.Hs_sophron_kernel.Config.f_task_count && v t < 32))
  in
  let on (rr t: u8) : Lemma (waits_on_peer v_N k.f_waits k.f_tasks rr t) =
    Hs_sophron_task.Abi.lemma_task_has_bit_zero t
  in
  Classical.forall_intro at;
  Classical.forall_intro_2 on;
  lemma_holds_intro v_N k.f_config k.f_waits k.f_running k.f_tasks;
  lemma_inv_parts v_N k

/// A store of a task state that keeps the peer of the task keeps the invariant.
let lemma_set_task_keeps (v_N: usize) (before after: t_Kernel v_N)
    (index: Hs_sophron_task.Abi.t_TaskIndex) (state: t_TaskState)
    : Lemma
      (requires task_set v_N before after index state /\ keeps_peer v_N before index state)
      (ensures inv v_N before ==> inv v_N after) =
  lemma_task_set_peers v_N before after index state;
  introduce inv v_N before ==> inv v_N after
  with _. begin
    lemma_inv_parts v_N before;
    lemma_inv_parts v_N after;
    lemma_holds_tasks v_N before.f_config before.f_waits before.f_running before.f_tasks
      after.f_tasks
  end

/// A change of no part that the invariant reads keeps it.
let lemma_frame_keeps (v_N: usize) (before after: t_Kernel v_N)
    : Lemma
      (requires
        after.f_config == before.f_config /\ after.f_waits == before.f_waits /\
        after.f_running == before.f_running /\ after.f_tasks == before.f_tasks)
      (ensures inv v_N before ==> inv v_N after) =
  lemma_inv_same v_N before after

/// [`Kernel::stop_task`]: a clear of the task from its peer, then the task is stopped and does
/// not run.
let lemma_stop_keeps (v_N: usize) (mid after: t_Kernel v_N)
    (task: Hs_sophron_task.Abi.t_TaskIndex) (between: t_Waits v_N)
    : Lemma
      (requires
        v task._0 < v (count_of mid.f_config) /\
        after.f_config == mid.f_config /\ after.f_tasks == mid.f_tasks /\
        (after.f_running == mid.f_running \/ after.f_running == Core_models.Option.Option_None) /\
        after.f_running =!= Core_models.Option.Option_Some task /\
        cleared v_N mid.f_waits between task
          (Hs_sophron_task.Abi.TaskIndex (peer_of v_N mid.f_tasks task._0)) /\
        after.f_waits == { between with f_stopped = between.f_stopped |. bit_of task })
      (ensures inv v_N mid ==> inv v_N after) =
  introduce inv v_N mid ==> inv v_N after
  with _. begin
    lemma_inv_parts v_N mid;
    lemma_inv_parts v_N after;
    Hs_sophron_kernel.Config.lemma_count_ok v_N mid.f_config;
    lemma_placed_stopped v_N between task (peer_of v_N mid.f_tasks task._0);
    lemma_holds_place v_N mid.f_config mid.f_waits between after.f_waits mid.f_running
      after.f_running mid.f_tasks after.f_tasks task (mk_u8 2) false
  end

/// [`Kernel::recv`]: a clear of the task from its peer, then the task receives.
let lemma_receive_keeps (v_N: usize) (mid after: t_Kernel v_N)
    (task: Hs_sophron_task.Abi.t_TaskIndex) (between: t_Waits v_N) (accept: bool)
    : Lemma
      (requires
        v task._0 < v (count_of mid.f_config) /\
        after.f_config == mid.f_config /\ after.f_tasks == mid.f_tasks /\
        after.f_running == mid.f_running /\
        cleared v_N mid.f_waits between task
          (Hs_sophron_task.Abi.TaskIndex (peer_of v_N mid.f_tasks task._0)) /\
        (let w1 = { between with f_receiving = between.f_receiving |. bit_of task } in
         after.f_waits == (if accept then { w1 with f_accepting = w1.f_accepting |. bit_of task }
           else w1)))
      (ensures inv v_N mid ==> inv v_N after) =
  introduce inv v_N mid ==> inv v_N after
  with _. begin
    lemma_inv_parts v_N mid;
    lemma_inv_parts v_N after;
    Hs_sophron_kernel.Config.lemma_count_ok v_N mid.f_config;
    lemma_placed_receiving v_N between task (peer_of v_N mid.f_tasks task._0) accept;
    lemma_holds_place v_N mid.f_config mid.f_waits between after.f_waits mid.f_running
      after.f_running mid.f_tasks after.f_tasks task (mk_u8 1) accept
  end

/// [`Kernel::send`]: the task names a new receiver `to`, is cleared from its old peer, and waits
/// in the queue of `to`.
let lemma_queue_keeps (v_N: usize) (before after: t_Kernel v_N)
    (task: Hs_sophron_task.Abi.t_TaskIndex) (between: t_Waits v_N)
    : Lemma
      (requires
        v task._0 < v (count_of before.f_config) /\
        v (peer_of v_N after.f_tasks task._0) < v (count_of before.f_config) /\
        after.f_config == before.f_config /\ after.f_running == before.f_running /\
        (forall (t: u8). t <> task._0 ==> peer_of v_N after.f_tasks t == peer_of v_N before.f_tasks t) /\
        cleared v_N before.f_waits between task
          (Hs_sophron_task.Abi.TaskIndex (peer_of v_N before.f_tasks task._0)) /\
        after.f_waits.f_runnable == between.f_runnable /\
        after.f_waits.f_receiving == between.f_receiving /\
        after.f_waits.f_accepting == between.f_accepting /\
        after.f_waits.f_stopped == between.f_stopped /\
        after.f_waits.f_serving == between.f_serving /\
        added v_N between.f_queued after.f_waits.f_queued
          (Hs_sophron_task.Abi.TaskIndex (peer_of v_N after.f_tasks task._0)) task)
      (ensures inv v_N before ==> inv v_N after) =
  introduce inv v_N before ==> inv v_N after
  with _. begin
    lemma_inv_parts v_N before;
    lemma_inv_parts v_N after;
    Hs_sophron_kernel.Config.lemma_count_ok v_N before.f_config;
    lemma_placed_queued v_N between after.f_waits task (peer_of v_N after.f_tasks task._0);
    lemma_holds_place v_N before.f_config before.f_waits between after.f_waits before.f_running
      after.f_running before.f_tasks after.f_tasks task (mk_u8 3) false
  end

/// [`Kernel::send`] up to the queue: the task stores its request, is cleared from its old peer,
/// and waits in the queue of the receiver that its request names.
let lemma_send_keeps (v_N: usize) (before after: t_Kernel v_N)
    (task: Hs_sophron_task.Abi.t_TaskIndex) (next: t_TaskState) (between: t_Waits v_N)
    : Lemma
      (requires
        v task._0 < v (count_of before.f_config) /\
        (inv v_N before ==> v next.f_outgoing.f_to._0 < v (count_of before.f_config)) /\
        after.f_config == before.f_config /\ after.f_running == before.f_running /\
        task_at v_N after.f_tasks task._0 == Core_models.Option.Option_Some next /\
        (forall (t: u8). t <> task._0 ==> task_at v_N after.f_tasks t == task_at v_N before.f_tasks t) /\
        cleared v_N before.f_waits between task
          (Hs_sophron_task.Abi.TaskIndex (peer_of v_N before.f_tasks task._0)) /\
        after.f_waits.f_runnable == between.f_runnable /\
        after.f_waits.f_receiving == between.f_receiving /\
        after.f_waits.f_accepting == between.f_accepting /\
        after.f_waits.f_stopped == between.f_stopped /\
        after.f_waits.f_serving == between.f_serving /\
        added v_N between.f_queued after.f_waits.f_queued next.f_outgoing.f_to task)
      (ensures inv v_N before ==> inv v_N after) =
  introduce inv v_N before ==> inv v_N after
  with _. begin
    lemma_inv_parts v_N before;
    lemma_inv_parts v_N after;
    Hs_sophron_kernel.Config.lemma_count_ok v_N before.f_config;
    let peers (t: u8) : Lemma (t <> task._0 ==> peer_of v_N after.f_tasks t == peer_of v_N before.f_tasks t) = () in
    Classical.forall_intro peers;
    assert (peer_of v_N after.f_tasks task._0 == next.f_outgoing.f_to._0);
    lemma_placed_queued v_N between after.f_waits task next.f_outgoing.f_to._0;
    lemma_holds_place v_N before.f_config before.f_waits between after.f_waits before.f_running
      after.f_running before.f_tasks after.f_tasks task (mk_u8 3) false
  end

/// [`Kernel::deliver_request`]: the sender is cleared from the queue of its receiver and waits in
/// the `serving` mask of that receiver. The invariant gives that the receiver is the peer of the
/// sender.
let lemma_serve_keeps (v_N: usize) (before after: t_Kernel v_N)
    (task receiver: Hs_sophron_task.Abi.t_TaskIndex) (between: t_Waits v_N)
    : Lemma
      (requires
        v task._0 < v (count_of before.f_config) /\
        (inv v_N before ==>
          v receiver._0 < v (count_of before.f_config) /\
          peer_of v_N before.f_tasks task._0 == receiver._0) /\
        after.f_config == before.f_config /\ after.f_running == before.f_running /\
        after.f_tasks == before.f_tasks /\
        cleared v_N before.f_waits between task receiver /\
        after.f_waits.f_runnable == between.f_runnable /\
        after.f_waits.f_receiving == between.f_receiving /\
        after.f_waits.f_accepting == between.f_accepting /\
        after.f_waits.f_stopped == between.f_stopped /\
        after.f_waits.f_queued == between.f_queued /\
        added v_N between.f_serving after.f_waits.f_serving receiver task)
      (ensures inv v_N before ==> inv v_N after) =
  introduce inv v_N before ==> inv v_N after
  with _. begin
    lemma_inv_parts v_N before;
    lemma_inv_parts v_N after;
    Hs_sophron_kernel.Config.lemma_count_ok v_N before.f_config;
    assert (Hs_sophron_task.Abi.TaskIndex (peer_of v_N before.f_tasks task._0) == receiver);
    lemma_placed_serving v_N between after.f_waits task receiver._0;
    lemma_holds_place v_N before.f_config before.f_waits between after.f_waits before.f_running
      after.f_running before.f_tasks after.f_tasks task (mk_u8 4) false
  end

/// A store of a task state changes only the state of that task.
let lemma_task_set_others (v_N: usize) (before after: t_Kernel v_N)
    (index: Hs_sophron_task.Abi.t_TaskIndex) (state: t_TaskState)
    : Lemma
      (requires task_set v_N before after index state)
      (ensures
        after.f_config == before.f_config /\ after.f_waits == before.f_waits /\
        after.f_running == before.f_running /\ after.f_halted == before.f_halted /\
        (forall (t: u8). t <> index._0 ==> task_at v_N after.f_tasks t == task_at v_N before.f_tasks t)) =
  ()

/// [`Kernel::restart`] after the stop: the task gets its boot state, and is runnable again. The
/// stop from `origin` gave that the task is stopped.
let lemma_restart_keeps (v_N: usize) (origin before after: t_Kernel v_N)
    (task: Hs_sophron_task.Abi.t_TaskIndex)
    : Lemma
      (requires
        v task._0 < v (count_of before.f_config) /\
        (inv v_N origin ==> inv v_N before /\
          Hs_sophron_task.Abi.task_has_bit before.f_waits.f_stopped task._0) /\
        after.f_config == before.f_config /\ after.f_running == before.f_running /\
        (forall (t: u8). t <> task._0 ==> task_at v_N after.f_tasks t == task_at v_N before.f_tasks t) /\
        after.f_waits == { before.f_waits with
          f_stopped = before.f_waits.f_stopped &. (~.(bit_of task));
          f_runnable = before.f_waits.f_runnable |. bit_of task })
      (ensures inv v_N origin ==> inv v_N after) =
  introduce inv v_N origin ==> inv v_N after
  with _. begin
    lemma_inv_parts v_N before;
    lemma_inv_parts v_N after;
    Hs_sophron_kernel.Config.lemma_count_ok v_N before.f_config;
    let peers (t: u8) : Lemma (t <> task._0 ==> peer_of v_N after.f_tasks t == peer_of v_N before.f_tasks t) = () in
    Classical.forall_intro peers;
    lemma_holds_restart v_N before.f_config before.f_waits after.f_waits before.f_running
      before.f_tasks after.f_tasks task
  end

/// A stopped task is in no `queued` and no `serving` mask, so a release of the clients of the
/// task does not complete the task itself.
let lemma_stopped_not_client (v_N: usize) (k: t_Kernel v_N) (t: Hs_sophron_task.Abi.t_TaskIndex)
    : Lemma
      ((inv v_N k /\ Hs_sophron_task.Abi.task_has_bit k.f_waits.f_stopped t._0) ==>
        ~(Hs_sophron_task.Abi.task_has_bit
          (impl_1__queued_to v_N k.f_waits t |. impl_1__served_by v_N k.f_waits t) t._0)) =
  introduce (inv v_N k /\ Hs_sophron_task.Abi.task_has_bit k.f_waits.f_stopped t._0) ==>
    ~(Hs_sophron_task.Abi.task_has_bit
      (impl_1__queued_to v_N k.f_waits t |. impl_1__served_by v_N k.f_waits t) t._0)
  with _. begin
    lemma_inv_parts v_N k;
    lemma_holds_on v_N k.f_config k.f_waits k.f_running k.f_tasks t._0 t._0;
    lemma_holds_at v_N k.f_config k.f_waits k.f_running k.f_tasks t._0;
    if v t._0 < 32 then
      Hs_sophron_task.Abi.lemma_task_has_bit_or (impl_1__queued_to v_N k.f_waits t)
        (impl_1__served_by v_N k.f_waits t) t._0
  end

/// Setting the bit of task `task` in `stopped` stops it.
let lemma_stopped_bit (v_N: usize) (w: t_Waits v_N) (task: Hs_sophron_task.Abi.t_TaskIndex)
    : Lemma (v task._0 < 32 ==> Hs_sophron_task.Abi.task_has_bit (w.f_stopped |. bit_of task) task._0) =
  if v task._0 < 32 then begin
    Hs_sophron_task.Abi.lemma_task_has_bit_own task._0 task._0;
    Hs_sophron_task.Abi.lemma_task_has_bit_or w.f_stopped (bit_of task) task._0
  end

/// [`Kernel::decide`]: the running task becomes the task that [`Kernel::highest`] picked from the
/// runnable tasks, which keeps the invariant.
let lemma_decide_run (v_N: usize) (before after: t_Kernel v_N) (eligible: u32)
    (selected: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex)
    : Lemma
      (requires
        picks v_N before eligible selected /\
        (forall (t: u8). Hs_sophron_task.Abi.task_has_bit eligible t ==>
          Hs_sophron_task.Abi.task_has_bit before.f_waits.f_runnable t) /\
        after == { before with f_running = selected })
      (ensures (inv v_N before ==> inv v_N after) /\
        (inv v_N before ==> running_ok v_N after.f_config after.f_waits selected)) =
  introduce inv v_N before ==> (inv v_N after /\ running_ok v_N after.f_config after.f_waits selected)
  with _. begin
    lemma_inv_parts v_N before;
    lemma_inv_parts v_N after;
    lemma_holds_run v_N before.f_config before.f_waits before.f_running selected before.f_tasks;
    lemma_holds_running v_N after.f_config after.f_waits after.f_running after.f_tasks
  end

/// [`Kernel::complete`]: a clear of the task from its peer, then the task is runnable.
let lemma_complete_keeps (v_N: usize) (mid after: t_Kernel v_N)
    (task: Hs_sophron_task.Abi.t_TaskIndex) (between: t_Waits v_N)
    : Lemma
      (requires
        v task._0 < v (count_of mid.f_config) /\
        after.f_config == mid.f_config /\ after.f_tasks == mid.f_tasks /\
        after.f_running == mid.f_running /\
        cleared v_N mid.f_waits between task
          (Hs_sophron_task.Abi.TaskIndex (peer_of v_N mid.f_tasks task._0)) /\
        after.f_waits == { between with f_runnable = between.f_runnable |. bit_of task })
      (ensures inv v_N mid ==> inv v_N after) =
  introduce inv v_N mid ==> inv v_N after
  with _. begin
    lemma_inv_parts v_N mid;
    lemma_inv_parts v_N after;
    Hs_sophron_kernel.Config.lemma_count_ok v_N mid.f_config;
    lemma_placed_runnable v_N between task (peer_of v_N mid.f_tasks task._0);
    lemma_holds_place v_N mid.f_config mid.f_waits between after.f_waits mid.f_running
      after.f_running mid.f_tasks after.f_tasks task (mk_u8 0) false
  end
"#
)]
pub(crate) fn inv<const N: usize>(kernel: &Kernel<N>) -> Prop {
    Prop::from(crate::config::count_ok(&kernel.config))
        & crate::config::sends_ok(&kernel.config)
        & holds(&kernel.config, &kernel.waits, kernel.running, &kernel.tasks)
}

/// Tells whether two kernel states agree on each part that the invariant reads: the
/// configuration, the wait states, the running task and the task states.
pub(crate) fn same_state<const N: usize>(first: &Kernel<N>, second: &Kernel<N>) -> Prop {
    hax_lib::prop::constructors::eq(first.config, second.config)
        & hax_lib::prop::constructors::eq(first.waits, second.waits)
        & hax_lib::prop::constructors::eq(first.running, second.running)
        & hax_lib::prop::constructors::eq(first.tasks, second.tasks)
}

/// Tells whether a request can move from `sender` to `receiver`: both are tasks of the
/// configuration and the request of the sender names the receiver (the precondition of
/// [`Kernel::deliver_request`] in a state that obeys the invariant).
pub(crate) fn deliverable<const N: usize>(
    kernel: &Kernel<N>,
    sender: TaskIndex,
    receiver: TaskIndex,
) -> bool {
    let count = kernel.config.task_count;
    sender.0 < count && receiver.0 < count && peer_of(&kernel.tasks, sender.0) == receiver.0
}

/// Tells whether a state that obeys the invariant can move a request from `sender` to
/// `receiver`.
#[hax_lib::fstar::after(
    r#"
/// After a send of task `task` to `to`, a request can move from `task` to `to`: the request of the
/// task names `to`, and the invariant gives both inside the configuration.
let lemma_sent_deliverable (v_N: usize) (after: t_Kernel v_N) (task to: Hs_sophron_task.Abi.t_TaskIndex)
    : Lemma
      (requires
        v task._0 < v (count_of after.f_config) /\
        Hs_sophron_task.Abi.task_has_bit (Hs_sophron_kernel.Config.send_mask_of v_N after.f_config task._0) to._0 /\
        peer_of v_N after.f_tasks task._0 == to._0)
      (ensures deliverable_if v_N after task to) =
  introduce inv v_N after ==> deliverable v_N after task to
  with _. begin
    lemma_inv_parts v_N after;
    Hs_sophron_kernel.Config.lemma_sends_ok v_N after.f_config task._0 to._0
  end

/// A task that the invariant holds in the queue of `receiver` names `receiver` in its request, so
/// that a request can move from it to `receiver`.
let lemma_queued_deliverable (v_N: usize) (k: t_Kernel v_N) (sender receiver: Hs_sophron_task.Abi.t_TaskIndex)
    : Lemma
      (requires
        v receiver._0 < v (count_of k.f_config) /\ v sender._0 < v (count_of k.f_config) /\
        Hs_sophron_task.Abi.task_has_bit (impl_1__queued_to v_N k.f_waits receiver) sender._0)
      (ensures deliverable_if v_N k sender receiver) =
  introduce inv v_N k ==> deliverable v_N k sender receiver
  with _. begin
    lemma_inv_parts v_N k;
    lemma_holds_on v_N k.f_config k.f_waits k.f_running k.f_tasks receiver._0 sender._0
  end
"#
)]
pub(crate) fn deliverable_if<const N: usize>(
    kernel: &Kernel<N>,
    sender: TaskIndex,
    receiver: TaskIndex,
) -> Prop {
    hax_lib::implies(inv(kernel), deliverable(kernel, sender, receiver))
}

/// Tells whether task `task` is stopped.
pub(crate) fn is_stopped<const N: usize>(kernel: &Kernel<N>, task: TaskIndex) -> bool {
    task_has_bit(kernel.waits.stopped, task.0)
}

/// Tells whether each task other than `task` that was stopped before is stopped after.
pub(crate) fn others_stay_stopped<const N: usize>(
    before: &Kernel<N>,
    after: &Kernel<N>,
    task: TaskIndex,
) -> Prop {
    // HA-ALLOW(HA-NO-CLOSURE): the F* quantifier of hax takes a closure.
    hax_lib::forall(|other: u8| {
        hax_lib::implies(
            other != task.0 && task_has_bit(before.waits.stopped, other),
            task_has_bit(after.waits.stopped, other),
        )
    })
}

/// Tells whether task `task` stays stopped from `before` to `after`, when the state obeys the
/// invariant and the task is stopped before.
pub(crate) fn stays_stopped_if<const N: usize>(
    before: &Kernel<N>,
    after: &Kernel<N>,
    task: TaskIndex,
) -> Prop {
    hax_lib::implies(
        inv(before) & Prop::from(is_stopped(before, task)),
        is_stopped(after, task),
    )
}

/// Tells whether task `task` is stopped after a phase that started from a state that obeys the
/// invariant, when the task is a task of the configuration (the contract of [`Kernel::stop_task`]).
pub(crate) fn stopped_if<const N: usize>(
    before: &Kernel<N>,
    after: &Kernel<N>,
    task: TaskIndex,
) -> Prop {
    hax_lib::implies(
        inv(before) & Prop::from(task.0 < before.config.task_count),
        is_stopped(after, task),
    )
}

/// Tells whether [`Kernel::stop_move`] obeys its rule: in a state that obeys the invariant, it
/// moved a task exactly when the task is in the configuration; the moved task is then stopped
/// when the state obeyed the invariant; and a task that is not moved leaves the state as it was.
pub(crate) fn stop_moved<const N: usize>(
    before: &Kernel<N>,
    after: &Kernel<N>,
    task: TaskIndex,
    moved: bool,
) -> Prop {
    let inside = task.0 < before.config.task_count;
    hax_lib::implies(inv(before), Prop::from(moved == inside))
        & hax_lib::implies(moved, stopped_if(before, after, task))
        & hax_lib::implies(!moved, same_state(before, after))
}

/// Tells whether `result` is `running`, or `None` in place of `task`.
pub(crate) fn running_without(
    running: Option<TaskIndex>,
    task: TaskIndex,
    result: Option<TaskIndex>,
) -> bool {
    let Some(current) = running else {
        return result.is_none();
    };
    let Some(kept) = result else {
        return current.0 == task.0;
    };
    current.0 != task.0 && kept.0 == current.0
}

/// Tells whether the task to run of an outcome is a task of the configuration that is not
/// stopped, or no task runs, when the step started from a state that obeys the invariant
/// (SPH-PROC-059).
#[hax_lib::fstar::after(
    r#"
/// The safe outcome runs no task, so it obeys the rule of the task to run.
let lemma_safe_runs (v_N: usize) (before after: t_Kernel v_N)
    : Lemma (runs_if v_N before after Hs_sophron_kernel.Event.impl_Outcome__SAFE) = ()
"#
)]
pub(crate) fn runs_if<const N: usize>(
    before: &Kernel<N>,
    after: &Kernel<N>,
    outcome: &Outcome,
) -> Prop {
    hax_lib::implies(
        inv(before),
        running_ok(&after.config, &after.waits, outcome.run),
    )
}

/// Tells whether a decode that gave `decoded` and the validation of the configuration that the
/// kernel holds both accept it (SPH-KRN-004, SPH-KRN-007).
pub(crate) fn accepted<const N: usize>(
    kernel: &Kernel<N>,
    decoded: &Result<(), crate::config::ConfigError>,
) -> bool {
    let Ok(()) = decoded else {
        return false;
    };
    let Ok(()) = kernel.config.validate() else {
        return false;
    };
    true
}

/// Tells whether a load gave a state that is not halted and obeys the invariant, for an accepted
/// configuration, and a halted state, for a refused one (SPH-PROC-059, SPH-KRN-089).
pub(crate) fn booted<const N: usize>(kernel: &Kernel<N>, accepted: bool) -> Prop {
    if accepted {
        return Prop::from(!is_halted(kernel)) & inv(kernel);
    }
    Prop::from(is_halted(kernel))
}

/// Tells whether a phase that moved the kernel from `before` to `after` kept the invariant
/// (SPH-PROC-059). Each phase states it as its contract, so that a phase needs no precondition and
/// the proof of each phase stands alone.
pub(crate) fn keeps<const N: usize>(before: &Kernel<N>, after: &Kernel<N>) -> Prop {
    hax_lib::implies(inv(before), inv(after))
}
