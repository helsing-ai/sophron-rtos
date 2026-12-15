module Hs_sophron_kernel.Bundle
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

let _ =
  (* This module has implicit dependencies, here we make them explicit. *)
  (* The implicit dependencies arise from typeclasses instances. *)
  let open Hs_sophron_table.Layout in
  let open Hs_sophron_task.Abi in
  ()

/// Tells whether a length fits in one payload.
let fits (len: u16) : bool =
  (Core_models.Convert.f_from #usize #u16 #FStar.Tactics.Typeclasses.solve len <: usize) <=.
  Hs_sophron_task.Abi.v_MAX_PAYLOAD

/// Gives the bit of interrupt record `index` in an interrupt mask, or 0 when the index is not below
/// the interrupt capacity (SPH-KRN-087).
let bit (index: usize) : u32 = Hs_sophron_task.Capacity.irq_bit index

/// Gives the earlier of two optional times.
let earliest (first second: Core_models.Option.t_Option u64) : Core_models.Option.t_Option u64 =
  match first <: Core_models.Option.t_Option u64 with
  | Core_models.Option.Option_Some first ->
    (match second <: Core_models.Option.t_Option u64 with
      | Core_models.Option.Option_Some second ->
        if second <. first
        then Core_models.Option.Option_Some second <: Core_models.Option.t_Option u64
        else Core_models.Option.Option_Some first <: Core_models.Option.t_Option u64
      | _ -> Core_models.Option.Option_Some first <: Core_models.Option.t_Option u64)
  | _ -> second

/// The period accounting of one task. It is outside the task state, so that a restart, which sets
/// the task state to its boot value, does not change it (SPH-KRN-052).
type t_PeriodState = {
  f_start_us:u64;
  f_used_us:u64
}

let impl_2: Core_models.Clone.t_Clone t_PeriodState =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_3__from__period': Core_models.Marker.t_Copy t_PeriodState

unfold
let impl_3__from__period = impl_3__from__period'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_4__from__period': Core_models.Fmt.t_Debug t_PeriodState

unfold
let impl_4__from__period = impl_4__from__period'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_5': Core_models.Marker.t_StructuralPartialEq t_PeriodState

unfold
let impl_5 = impl_5'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_6': Core_models.Cmp.t_PartialEq t_PeriodState t_PeriodState

unfold
let impl_6 = impl_6'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_7__from__period': Core_models.Cmp.t_Eq t_PeriodState

unfold
let impl_7__from__period = impl_7__from__period'

/// The state at the boot event: the first period starts at time zero, with nothing used.
let impl__BOOT: t_PeriodState = { f_start_us = mk_u64 0; f_used_us = mk_u64 0 } <: t_PeriodState

/// Tells whether `result` is the start of the period that holds `time_us` (SPH-PROC-050). A period
/// of 0, or a time not later than `start_us`, gives `start_us`. Else the result is a whole number
/// of periods after `start_us`, not later than `time_us`, and less than one period before it.
let is_period_start (start_us period_us time_us result: u64) : bool =
  if period_us =. mk_u64 0 || time_us <=. start_us
  then result =. start_us
  else
    start_us <=. result && result <=. time_us &&
    ((Core_models.Num.impl_u64__wrapping_sub result start_us <: u64) %! period_us <: u64) =.
    mk_u64 0 &&
    (Core_models.Num.impl_u64__wrapping_sub time_us result <: u64) <. period_us

/// Gives the start of the period that holds `time_us`, for periods of `period_us` that start at
/// `start_us`. The result is not later than `time_us`, and not earlier than `start_us`.
/// The function uses a remainder and a subtraction, not a division and a multiplication, because
/// the F\\* library of the hax pin gives no model of `u64::checked_div` and no exact model of
/// `u64::saturating_mul` (SPH-PROC-050).
/// @relation(SPH-KRN-052, SPH-PROC-050, scope=function)
let current_start (start_us period_us time_us: u64)
    : Prims.Pure u64
      Prims.l_True
      (ensures
        fun result ->
          let result:u64 = result in
          is_period_start start_us period_us time_us result) =
  if period_us =. mk_u64 0 || time_us <=. start_us
  then start_us
  else
    let elapsed:u64 = Core_models.Num.impl_u64__saturating_sub time_us start_us in
    let into_period:u64 = elapsed %! period_us in
    Core_models.Num.impl_u64__saturating_sub time_us into_period

/// Gives the period accounting at `time_us`: a period that ended starts the current period with
/// nothing used (SPH-KRN-052).
let next_period (period: t_PeriodState) (period_us time_us: u64) : t_PeriodState =
  let start_us:u64 = current_start period.f_start_us period_us time_us in
  if start_us =. period.f_start_us
  then period
  else { f_start_us = start_us; f_used_us = mk_u64 0 } <: t_PeriodState

/// Tells whether an outcome is [`Outcome::SAFE`], field by field.
let is_safe (outcome: Hs_sophron_kernel.Event.t_Outcome) : bool =
  match
    outcome.Hs_sophron_kernel.Event.f_run,
    outcome.Hs_sophron_kernel.Event.f_result,
    outcome.Hs_sophron_kernel.Event.f_transfer,
    outcome.Hs_sophron_kernel.Event.f_alarm_us
    <:
    (Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex &
      Core_models.Option.t_Option Hs_sophron_task.Abi.t_SyscallReturn &
      Core_models.Option.t_Option Hs_sophron_kernel.Event.t_Transfer &
      Core_models.Option.t_Option u64)
  with
  | Core_models.Option.Option_None ,
  Core_models.Option.Option_None ,
  Core_models.Option.Option_None ,
  Core_models.Option.Option_None  ->
    outcome.Hs_sophron_kernel.Event.f_safe_state &&
    outcome.Hs_sophron_kernel.Event.f_masked_irqs =. Core_models.Num.impl_u32__MAX &&
    outcome.Hs_sophron_kernel.Event.f_reset =. mk_u32 0
  | _ -> false

/// Tells whether the bit of task `task` in `after` is its bit in `before`, cleared when `cleared`.
let bit_after (before after: u32) (task: u8) (cleared: bool) : bool =
  (Hs_sophron_task.Abi.task_has_bit after task <: bool) =.
  ((Hs_sophron_task.Abi.task_has_bit before task <: bool) && (~.cleared <: bool))

/// Tells whether the bit of task `task` in `after` is its bit in `before`, set when `added`.
let bit_added (before after: u32) (task: u8) (added: bool) : bool =
  (Hs_sophron_task.Abi.task_has_bit after task <: bool) =.
  ((Hs_sophron_task.Abi.task_has_bit before task <: bool) || added)

/// The wait state that [`placed`] adds a task to.
let v_RUNNABLE: u8 = mk_u8 0

/// See [`RUNNABLE`].
let v_RECEIVING: u8 = mk_u8 1

/// See [`RUNNABLE`].
let v_STOPPED: u8 = mk_u8 2

/// See [`RUNNABLE`].
let v_QUEUED: u8 = mk_u8 3

/// See [`RUNNABLE`].
let v_SERVING: u8 = mk_u8 4

/// Gives the mask of receiver `receiver` in an array of masks, or 0 outside the array.
let mask_at (v_N: usize) (masks: t_Array u32 v_N) (receiver: u8) : u32 =
  match
    Core_models.Slice.impl__get #u32
      #usize
      (masks <: t_Slice u32)
      (Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve receiver <: usize)
    <:
    Core_models.Option.t_Option u32
  with
  | Core_models.Option.Option_Some mask -> mask
  | _ -> mk_u32 0

/// Tells whether `after` is `before` with task `task` added to the mask of `receiver`, when the
/// receiver is in the array and the task has a bit (the contract of [`Waits::add`]). The lemma after it proves the
/// contract for an index store of the mask with the task bit set.
let added
      (v_N: usize)
      (before after: t_Array u32 v_N)
      (receiver task: Hs_sophron_task.Abi.t_TaskIndex)
    : Hax_lib.Prop.t_Prop =
  let inside:bool =
    (Core_models.Convert.f_from #usize
        #u8
        #FStar.Tactics.Typeclasses.solve
        receiver.Hs_sophron_task.Abi._0
      <:
      usize) <.
    v_N &&
    (Core_models.Convert.f_from #usize
        #u8
        #FStar.Tactics.Typeclasses.solve
        task.Hs_sophron_task.Abi._0
      <:
      usize) <.
    Hs_sophron_task.Capacity.v_MAX_TASKS
  in
  forall (at: u8).
    forall (other: u8).
      let hit:bool =
        inside && at =. receiver.Hs_sophron_task.Abi._0 && other =. task.Hs_sophron_task.Abi._0
      in
      b2t (bit_added (mask_at v_N before at <: u32) (mask_at v_N after at <: u32) other hit <: bool)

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

/// Tells whether exactly one of the two values is true.
let one_of_two (first second: bool) : bool = first <>. second

/// Tells whether exactly one of the three values is true.
let one_of_three (first second third: bool) : bool =
  if first then ~.(second || third) else one_of_two second third

/// Tells whether exactly one of the four values is true.
let one_of_four (first second third fourth: bool) : bool =
  if first then ~.(second || third || fourth) else one_of_three second third fourth

/// Tells whether exactly one of the five values is true.
let one_of_five (first second third fourth fifth: bool) : bool =
  if first then ~.(second || third || fourth || fifth) else one_of_four second third fourth fifth

/// Tells whether `result` is `running`, or `None` in place of `task`.
let running_without
      (running: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (result: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex)
    : bool =
  match running <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex with
  | Core_models.Option.Option_Some current ->
    (match result <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex with
      | Core_models.Option.Option_Some kept ->
        current.Hs_sophron_task.Abi._0 <>. task.Hs_sophron_task.Abi._0 &&
        kept.Hs_sophron_task.Abi._0 =. current.Hs_sophron_task.Abi._0
      | _ -> current.Hs_sophron_task.Abi._0 =. task.Hs_sophron_task.Abi._0)
  | _ -> Core_models.Option.impl__is_none #Hs_sophron_task.Abi.t_TaskIndex result

/// Gives `running`, or `None` when it is `task`: a stopped task does not run.
let without
      (running: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
    : Prims.Pure (Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex = result in
          running_without running task result) =
  match running <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex with
  | Core_models.Option.Option_Some current ->
    if current =. task
    then
      Core_models.Option.Option_None <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex
    else
      Core_models.Option.Option_Some current
      <:
      Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex
  | _ ->
    Core_models.Option.Option_None <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex

/// An armed timer (SPH-KRN-021).
type t_Timer = {
  f_deadline_us:u64;
  f_bits:u32
}

let impl_3: Core_models.Clone.t_Clone t_Timer =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_4__from__state': Core_models.Marker.t_Copy t_Timer

unfold
let impl_4__from__state = impl_4__from__state'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_5__from__state': Core_models.Fmt.t_Debug t_Timer

unfold
let impl_5__from__state = impl_5__from__state'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_6__from__state': Core_models.Marker.t_StructuralPartialEq t_Timer

unfold
let impl_6__from__state = impl_6__from__state'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_7': Core_models.Cmp.t_PartialEq t_Timer t_Timer

unfold
let impl_7 = impl_7'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_8': Core_models.Cmp.t_Eq t_Timer

unfold
let impl_8 = impl_8'

/// The request of a task that sends (SPH-KRN-040). The payload stays in the outbox of the task.
type t_Outgoing = {
  f_to:Hs_sophron_task.Abi.t_TaskIndex;
  f_op:u16;
  f_len:u16;
  f_reply_capacity:u16
}

let impl_9: Core_models.Clone.t_Clone t_Outgoing =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_10': Core_models.Marker.t_Copy t_Outgoing

unfold
let impl_10 = impl_10'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_11': Core_models.Fmt.t_Debug t_Outgoing

unfold
let impl_11 = impl_11'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_12': Core_models.Marker.t_StructuralPartialEq t_Outgoing

unfold
let impl_12 = impl_12'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_13': Core_models.Cmp.t_PartialEq t_Outgoing t_Outgoing

unfold
let impl_13 = impl_13'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_14': Core_models.Cmp.t_Eq t_Outgoing

unfold
let impl_14 = impl_14'

let impl__NONE: t_Outgoing =
  {
    f_to = Hs_sophron_task.Abi.TaskIndex (mk_u8 0) <: Hs_sophron_task.Abi.t_TaskIndex;
    f_op = mk_u16 0;
    f_len = mk_u16 0;
    f_reply_capacity = mk_u16 0
  }
  <:
  t_Outgoing

/// The wait state of every task. Bit `n` of a mask stands for task `n`. Each task of the
/// configuration is in exactly one of these: `runnable`, `receiving`, `stopped`, one `queued`
/// mask, or one `serving` mask. A task outside the configuration is in none of them.
type t_Waits (v_N: usize) = {
  f_runnable:u32;
  f_receiving:u32;
  f_accepting:u32;
  f_stopped:u32;
  f_queued:t_Array u32 v_N;
  f_serving:t_Array u32 v_N
}

/// Tells whether the four masks of `after` are those of `before` with task `task` removed.
let masks_cleared (v_N: usize) (before after: t_Waits v_N) (task other: u8) : bool =
  let is_task:bool = other =. task in
  bit_after before.f_runnable after.f_runnable other is_task &&
  bit_after before.f_receiving after.f_receiving other is_task &&
  bit_after before.f_accepting after.f_accepting other is_task &&
  bit_after before.f_stopped after.f_stopped other is_task

/// Tells whether the four masks of `after` are those of `between`, with task `task` added to the
/// mask of `place`, and to `accepting` too when `accept` and `place` is [`RECEIVING`].
let masks_placed
      (v_N: usize)
      (between after: t_Waits v_N)
      (task place: u8)
      (accept: bool)
      (other: u8)
    : bool =
  let is_task:bool = other =. task in
  let receives:bool = is_task && place =. v_RECEIVING in
  bit_added between.f_runnable after.f_runnable other (is_task && (place =. v_RUNNABLE <: bool)) &&
  bit_added between.f_receiving after.f_receiving other receives &&
  bit_added between.f_accepting after.f_accepting other (receives && accept) &&
  bit_added between.f_stopped after.f_stopped other (is_task && (place =. v_STOPPED <: bool))

/// Tells whether the running task is a task of the configuration that is not stopped, or no task
/// runs.
let running_ok
      (v_N: usize)
      (config: Hs_sophron_kernel.Config.t_Config v_N)
      (waits: t_Waits v_N)
      (running: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex)
    : bool =
  match running <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex with
  | Core_models.Option.Option_Some running ->
    running.Hs_sophron_task.Abi._0 <. config.Hs_sophron_kernel.Config.f_task_count &&
    ~.(Hs_sophron_task.Abi.task_has_bit waits.f_stopped running.Hs_sophron_task.Abi._0 <: bool)
  | _ -> true

/// Tells whether a task that becomes the running task is a runnable task of the configuration, or
/// no task runs.
let runs_runnable
      (v_N: usize)
      (config: Hs_sophron_kernel.Config.t_Config v_N)
      (waits: t_Waits v_N)
      (running: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex)
    : bool =
  match running <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex with
  | Core_models.Option.Option_Some running ->
    running.Hs_sophron_task.Abi._0 <. config.Hs_sophron_kernel.Config.f_task_count &&
    Hs_sophron_task.Abi.task_has_bit waits.f_runnable running.Hs_sophron_task.Abi._0
  | _ -> true

let impl_15 (v_N: usize) : Core_models.Clone.t_Clone (t_Waits v_N) =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_16': v_N: usize -> Core_models.Marker.t_Copy (t_Waits v_N)

unfold
let impl_16 (v_N: usize) = impl_16' v_N

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_17': v_N: usize -> Core_models.Fmt.t_Debug (t_Waits v_N)

unfold
let impl_17 (v_N: usize) = impl_17' v_N

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_18': v_N: usize -> Core_models.Marker.t_StructuralPartialEq (t_Waits v_N)

unfold
let impl_18 (v_N: usize) = impl_18' v_N

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_19': v_N: usize -> Core_models.Cmp.t_PartialEq (t_Waits v_N) (t_Waits v_N)

unfold
let impl_19 (v_N: usize) = impl_19' v_N

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_20': v_N: usize -> Core_models.Cmp.t_Eq (t_Waits v_N)

unfold
let impl_20 (v_N: usize) = impl_20' v_N

/// The boot state of SPH-KRN-011: each task in `tasks` is runnable.
let impl_1__boot (v_N: usize) (tasks: u32) : t_Waits v_N =
  {
    f_runnable = tasks;
    f_receiving = mk_u32 0;
    f_accepting = mk_u32 0;
    f_stopped = mk_u32 0;
    f_queued = Rust_primitives.Hax.repeat (mk_u32 0) v_N;
    f_serving = Rust_primitives.Hax.repeat (mk_u32 0) v_N
  }
  <:
  t_Waits v_N

/// Gives the tasks that wait for task `receiver` to take their request.
let impl_1__queued_to (v_N: usize) (self: t_Waits v_N) (receiver: Hs_sophron_task.Abi.t_TaskIndex)
    : u32 =
  match
    Core_models.Slice.impl__get #u32
      #usize
      (self.f_queued <: t_Slice u32)
      (Hs_sophron_task.Abi.impl_TaskIndex__as_usize receiver <: usize)
    <:
    Core_models.Option.t_Option u32
  with
  | Core_models.Option.Option_Some mask -> mask
  | _ -> mk_u32 0

/// Gives the tasks that wait for the reply of task `server`.
let impl_1__served_by (v_N: usize) (self: t_Waits v_N) (server: Hs_sophron_task.Abi.t_TaskIndex)
    : u32 =
  match
    Core_models.Slice.impl__get #u32
      #usize
      (self.f_serving <: t_Slice u32)
      (Hs_sophron_task.Abi.impl_TaskIndex__as_usize server <: usize)
    <:
    Core_models.Option.t_Option u32
  with
  | Core_models.Option.Option_Some mask -> mask
  | _ -> mk_u32 0

/// Tells whether the `queued` and `serving` masks of `receiver` in `after` are those of `before`,
/// with task `task` removed when `receiver` is `peer`.
let queues_cleared (v_N: usize) (before after: t_Waits v_N) (task peer receiver other: u8) : bool =
  let at:Hs_sophron_task.Abi.t_TaskIndex =
    Hs_sophron_task.Abi.TaskIndex receiver <: Hs_sophron_task.Abi.t_TaskIndex
  in
  let hit:bool = other =. task && receiver =. peer in
  bit_after (impl_1__queued_to v_N before at <: u32)
    (impl_1__queued_to v_N after at <: u32)
    other
    hit &&
  bit_after (impl_1__served_by v_N before at <: u32)
    (impl_1__served_by v_N after at <: u32)
    other
    hit

/// Tells whether `after` is `before` with task `task` removed from each wait state that
/// [`Waits::clear`] changes: the four masks, and the `queued` and `serving` masks of `peer`.
let cleared (v_N: usize) (before after: t_Waits v_N) (task peer: Hs_sophron_task.Abi.t_TaskIndex)
    : Hax_lib.Prop.t_Prop =
  (forall (other: u8).
      b2t (masks_cleared v_N before after task.Hs_sophron_task.Abi._0 other <: bool)) /\
  (forall (receiver: u8).
      forall (other: u8).
        b2t
        (queues_cleared v_N
            before
            after
            task.Hs_sophron_task.Abi._0
            peer.Hs_sophron_task.Abi._0
            receiver
            other
          <:
          bool))

/// Tells whether the `queued` and `serving` masks of `receiver` in `after` are those of `between`,
/// with task `task` added to the mask of `peer` that `place` names.
let queues_placed (v_N: usize) (between after: t_Waits v_N) (task peer place receiver other: u8)
    : bool =
  let at:Hs_sophron_task.Abi.t_TaskIndex =
    Hs_sophron_task.Abi.TaskIndex receiver <: Hs_sophron_task.Abi.t_TaskIndex
  in
  let hit:bool = other =. task && receiver =. peer in
  bit_added (impl_1__queued_to v_N between at <: u32)
    (impl_1__queued_to v_N after at <: u32)
    other
    (hit && (place =. v_QUEUED <: bool)) &&
  bit_added (impl_1__served_by v_N between at <: u32)
    (impl_1__served_by v_N after at <: u32)
    other
    (hit && (place =. v_SERVING <: bool))

[@@ "opaque_to_smt"]

/// Tells whether `after` is `between` with task `task` added to one wait state: `place` names it,
/// and `peer` is the receiver of a [`QUEUED`] or a [`SERVING`] task. Each other bit is the bit of
/// `between`. The predicate is opaque; the lemmas after it introduce and use it.
let placed
      (v_N: usize)
      (between after: t_Waits v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (peer place: u8)
      (accept: bool)
    : Hax_lib.Prop.t_Prop =
  (forall (other: u8).
      b2t (masks_placed v_N between after task.Hs_sophron_task.Abi._0 place accept other <: bool)) /\
  (forall (receiver: u8).
      forall (other: u8).
        b2t
        (queues_placed v_N between after task.Hs_sophron_task.Abi._0 peer place receiver other
          <:
          bool))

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

/// Removes a task from each wait state. `peer` is the receiver of the last request of the
/// task: the only `queued` and `serving` masks that can hold the task.
let impl_1__clear (v_N: usize) (self: t_Waits v_N) (task peer: Hs_sophron_task.Abi.t_TaskIndex)
    : Prims.Pure (t_Waits v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Waits v_N = self_e_future in
          cleared v_N self self_e_future task peer) =
  let keep:u32 = ~.(Hs_sophron_task.Abi.impl_TaskIndex__bit task <: u32) in
  let self:t_Waits v_N = { self with f_runnable = self.f_runnable &. keep } <: t_Waits v_N in
  let self:t_Waits v_N = { self with f_receiving = self.f_receiving &. keep } <: t_Waits v_N in
  let self:t_Waits v_N = { self with f_accepting = self.f_accepting &. keep } <: t_Waits v_N in
  let self:t_Waits v_N = { self with f_stopped = self.f_stopped &. keep } <: t_Waits v_N in
  let at:usize = Hs_sophron_task.Abi.impl_TaskIndex__as_usize peer in
  if at >=. v_N
  then self
  else
    let self:t_Waits v_N =
      {
        self with
        f_queued
        =
        Rust_primitives.Hax.Monomorphized_update_at.update_at_usize self.f_queued
          at
          ((self.f_queued.[ at ] <: u32) &. keep <: u32)
      }
      <:
      t_Waits v_N
    in
    let self:t_Waits v_N =
      {
        self with
        f_serving
        =
        Rust_primitives.Hax.Monomorphized_update_at.update_at_usize self.f_serving
          at
          ((self.f_serving.[ at ] <: u32) &. keep <: u32)
      }
      <:
      t_Waits v_N
    in
    let _:Prims.unit = () in
    self

/// Adds `task` to the mask of `receiver` in `masks`. A receiver outside the capacity changes no
/// mask.
let impl_1__add
      (v_N: usize)
      (masks: t_Array u32 v_N)
      (receiver task: Hs_sophron_task.Abi.t_TaskIndex)
    : Prims.Pure (t_Array u32 v_N)
      Prims.l_True
      (ensures
        fun masks_future ->
          let masks_future:t_Array u32 v_N = masks_future in
          added v_N masks masks_future receiver task) =
  let at:usize = Hs_sophron_task.Abi.impl_TaskIndex__as_usize receiver in
  if at >=. v_N
  then
    let _:Prims.unit = lemma_added_same v_N masks receiver task in
    masks
  else
    let _:Prims.unit = lemma_added_update v_N masks receiver task in
    let masks:t_Array u32 v_N =
      Rust_primitives.Hax.Monomorphized_update_at.update_at_usize masks
        at
        ((masks.[ at ] <: u32) |. (Hs_sophron_task.Abi.impl_TaskIndex__bit task <: u32) <: u32)
    in
    let _:Prims.unit = () in
    masks

/// The values of one task.
type t_TaskState = {
  f_pending:u32;
  f_recv_mask:u32;
  f_timer:Core_models.Option.t_Option t_Timer;
  f_used_us:u64;
  f_generation:u16;
  f_result:Core_models.Option.t_Option Hs_sophron_task.Abi.t_SyscallReturn;
  f_fault:Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind;
  f_outgoing:t_Outgoing
}

/// The kernel core, with a capacity of `N` tasks. An image uses the default capacity of
/// [`MAX_TASKS`]; a proof uses a small capacity, so that the model checker holds a small state.
type t_Kernel (v_N: usize) = {
  f_config:Hs_sophron_kernel.Config.t_Config v_N;
  f_tasks:t_Array t_TaskState v_N;
  f_waits:t_Waits v_N;
  f_transfer:Core_models.Option.t_Option Hs_sophron_kernel.Event.t_Transfer;
  f_masked_irqs:u32;
  f_running:Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex;
  f_last_time_us:u64;
  f_booted:bool;
  f_halted:Core_models.Option.t_Option Hs_sophron_kernel.Event.t_HaltReason;
  f_reset:u32;
  f_periods:t_Array t_PeriodState v_N;
  f_throttled:u32;
  f_device_id:Core_models.Option.t_Option Hs_sophron_task.Abi.t_DeviceId
}

/// Tells whether the image table grants `grant` to a task.
let impl__granted
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (grant: u8)
    : bool =
  match
    Hs_sophron_kernel.Config.impl_2__task v_N self.f_config task
    <:
    Core_models.Option.t_Option Hs_sophron_kernel.Config.t_TaskConfig
  with
  | Core_models.Option.Option_Some config ->
    (config.Hs_sophron_kernel.Config.f_grants &. grant <: u8) <>. mk_u8 0
  | _ -> false

/// Gives the fault of the task of `index` when it is stopped, and `None` for a task that runs
/// or an index outside the capacity.
let impl__stopped_fault (v_N: usize) (self: t_Kernel v_N) (index: usize)
    : Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind =
  match
    Core_models.Convert.f_try_from #u8 #usize #FStar.Tactics.Typeclasses.solve index,
    Core_models.Slice.impl__get #t_TaskState #usize (self.f_tasks <: t_Slice t_TaskState) index
    <:
    (Core_models.Result.t_Result u8 Core_models.Num.Error.t_TryFromIntError &
      Core_models.Option.t_Option t_TaskState)
  with
  | Core_models.Result.Result_Ok task, Core_models.Option.Option_Some state ->
    if
      (self.f_waits.f_stopped &.
        (Hs_sophron_task.Abi.impl_TaskIndex__bit (Hs_sophron_task.Abi.TaskIndex task
              <:
              Hs_sophron_task.Abi.t_TaskIndex)
          <:
          u32)
        <:
        u32) =.
      mk_u32 0
    then
      Core_models.Option.Option_None <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind
    else state.f_fault
  | _ ->
    Core_models.Option.Option_None <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind

/// Gives part `part` of the fault record (SPH-KRN-064). The loop runs over the tasks of the
/// configuration, not over the 32 tasks of a part, so its bound is the task capacity of the
/// kernel.
let impl__fault_part (v_N: usize) (self: t_Kernel v_N) (part: u8) : Hs_sophron_task.Abi.t_FaultPart =
  let kinds:t_Array (Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind) (mk_usize 32) =
    Rust_primitives.Hax.repeat (Core_models.Option.Option_None
        <:
        Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind)
      (mk_usize 32)
  in
  let first:usize =
    Core_models.Num.impl_usize__saturating_mul (Core_models.Convert.f_from #usize
          #u8
          #FStar.Tactics.Typeclasses.solve
          part
        <:
        usize)
      Hs_sophron_task.Abi.v_FAULT_PART_TASKS
  in
  let kinds:t_Array (Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind) (mk_usize 32) =
    Rust_primitives.Hax.Folds.fold_range (mk_usize 0)
      v_N
      (fun kinds temp_1_ ->
          let kinds:t_Array (Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind)
            (mk_usize 32) =
            kinds
          in
          let _:usize = temp_1_ in
          true)
      kinds
      (fun kinds index ->
          let kinds:t_Array (Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind)
            (mk_usize 32) =
            kinds
          in
          let index:usize = index in
          if
            (index >=. first <: bool) &&
            ((Core_models.Num.impl_usize__wrapping_sub index first <: usize) <.
              Hs_sophron_task.Abi.v_FAULT_PART_TASKS
              <:
              bool)
          then
            let kinds:t_Array (Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind)
              (mk_usize 32) =
              Rust_primitives.Hax.Monomorphized_update_at.update_at_usize kinds
                (Core_models.Num.impl_usize__wrapping_sub index first <: usize)
                (impl__stopped_fault v_N self index
                  <:
                  Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind)
            in
            kinds
          else kinds)
  in
  { Hs_sophron_task.Abi.f_kinds = kinds } <: Hs_sophron_task.Abi.t_FaultPart

let impl_1 (v_N: usize) : Core_models.Clone.t_Clone (t_Kernel v_N) =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_2__from__kernel': v_N: usize -> Core_models.Fmt.t_Debug (t_Kernel v_N)

unfold
let impl_2__from__kernel (v_N: usize) = impl_2__from__kernel' v_N

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_3__from__kernel': v_N: usize -> Core_models.Marker.t_StructuralPartialEq (t_Kernel v_N)

unfold
let impl_3__from__kernel (v_N: usize) = impl_3__from__kernel' v_N

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_4': v_N: usize -> Core_models.Cmp.t_PartialEq (t_Kernel v_N) (t_Kernel v_N)

unfold
let impl_4 (v_N: usize) = impl_4' v_N

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_5__from__kernel': v_N: usize -> Core_models.Cmp.t_Eq (t_Kernel v_N)

unfold
let impl_5__from__kernel (v_N: usize) = impl_5__from__kernel' v_N

/// Sets the interrupt masks, the transfer, the restart and throttle masks of the boot, and the
/// kernel not halted.
let impl__reset_masks (v_N: usize) (self: t_Kernel v_N) : t_Kernel v_N =
  let self:t_Kernel v_N =
    {
      self with
      f_transfer
      =
      Core_models.Option.Option_None
      <:
      Core_models.Option.t_Option Hs_sophron_kernel.Event.t_Transfer
    }
    <:
    t_Kernel v_N
  in
  let self:t_Kernel v_N =
    { self with f_masked_irqs = Core_models.Num.impl_u32__MAX } <: t_Kernel v_N
  in
  let self:t_Kernel v_N =
    {
      self with
      f_halted
      =
      Core_models.Option.Option_None
      <:
      Core_models.Option.t_Option Hs_sophron_kernel.Event.t_HaltReason
    }
    <:
    t_Kernel v_N
  in
  let self:t_Kernel v_N = { self with f_reset = mk_u32 0 } <: t_Kernel v_N in
  let self:t_Kernel v_N = { self with f_throttled = mk_u32 0 } <: t_Kernel v_N in
  self

/// Sets the time of the last event, the boot flag and the device ID of the boot.
let impl__reset_clock (v_N: usize) (self: t_Kernel v_N) : t_Kernel v_N =
  let self:t_Kernel v_N = { self with f_last_time_us = mk_u64 0 } <: t_Kernel v_N in
  let self:t_Kernel v_N = { self with f_booted = false } <: t_Kernel v_N in
  let self:t_Kernel v_N =
    {
      self with
      f_device_id
      =
      Core_models.Option.Option_None <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_DeviceId
    }
    <:
    t_Kernel v_N
  in
  self

/// Gives the reason for the halted state, or `None` while the kernel runs.
let impl__halt_reason (v_N: usize) (self: t_Kernel v_N)
    : Core_models.Option.t_Option Hs_sophron_kernel.Event.t_HaltReason = self.f_halted

/// Gives the number of tasks in the configuration.
let impl__task_count (v_N: usize) (self: t_Kernel v_N) : u8 =
  self.f_config.Hs_sophron_kernel.Config.f_task_count

let impl__task_ref (v_N: usize) (self: t_Kernel v_N) (index: Hs_sophron_task.Abi.t_TaskIndex)
    : Core_models.Option.t_Option t_TaskState =
  if index.Hs_sophron_task.Abi._0 >=. self.f_config.Hs_sophron_kernel.Config.f_task_count
  then Core_models.Option.Option_None <: Core_models.Option.t_Option t_TaskState
  else
    Core_models.Slice.impl__get #t_TaskState
      #usize
      (self.f_tasks <: t_Slice t_TaskState)
      (Hs_sophron_task.Abi.impl_TaskIndex__as_usize index <: usize)

/// Gives the earliest armed timer deadline.
let impl__next_timer (v_N: usize) (self: t_Kernel v_N) : Core_models.Option.t_Option u64 =
  let next:Core_models.Option.t_Option u64 =
    Core_models.Option.Option_None <: Core_models.Option.t_Option u64
  in
  Rust_primitives.Hax.Folds.fold_range (mk_u8 0)
    self.f_config.Hs_sophron_kernel.Config.f_task_count
    (fun next temp_1_ ->
        let next:Core_models.Option.t_Option u64 = next in
        let _:u8 = temp_1_ in
        true)
    next
    (fun next index ->
        let next:Core_models.Option.t_Option u64 = next in
        let index:u8 = index in
        match
          impl__task_ref v_N
            self
            (Hs_sophron_task.Abi.TaskIndex index <: Hs_sophron_task.Abi.t_TaskIndex)
          <:
          Core_models.Option.t_Option t_TaskState
        with
        | Core_models.Option.Option_Some state ->
          (match state.f_timer <: Core_models.Option.t_Option t_Timer with
            | Core_models.Option.Option_Some timer ->
              let next:Core_models.Option.t_Option u64 =
                earliest next
                  (Core_models.Option.Option_Some timer.f_deadline_us
                    <:
                    Core_models.Option.t_Option u64)
              in
              next
            | _ -> next)
        | _ -> next)

let impl__check_running (v_N: usize) (self: t_Kernel v_N) (task: Hs_sophron_task.Abi.t_TaskIndex)
    : Core_models.Option.t_Option Hs_sophron_kernel.Event.t_ContractViolation =
  if
    self.f_running =.
    (Core_models.Option.Option_Some task
      <:
      Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex)
  then
    Core_models.Option.Option_None
    <:
    Core_models.Option.t_Option Hs_sophron_kernel.Event.t_ContractViolation
  else
    Core_models.Option.Option_Some
    (Hs_sophron_kernel.Event.ContractViolation_WrongTask
      <:
      Hs_sophron_kernel.Event.t_ContractViolation)
    <:
    Core_models.Option.t_Option Hs_sophron_kernel.Event.t_ContractViolation

let impl__find_event_violation
      (v_N: usize)
      (self: t_Kernel v_N)
      (kind: Hs_sophron_kernel.Event.t_EventKind)
    : Core_models.Option.t_Option Hs_sophron_kernel.Event.t_ContractViolation =
  match kind <: Hs_sophron_kernel.Event.t_EventKind with
  | Hs_sophron_kernel.Event.EventKind_Syscall
    { Hs_sophron_kernel.Event.f_task = task ; Hs_sophron_kernel.Event.f_call = _ } ->
    impl__check_running v_N self task
  | _ ->
    match kind <: Hs_sophron_kernel.Event.t_EventKind with
    | Hs_sophron_kernel.Event.EventKind_Fault
      { Hs_sophron_kernel.Event.f_task = task ; Hs_sophron_kernel.Event.f_kind = _ } ->
      impl__check_running v_N self task
    | _ ->
      match kind <: Hs_sophron_kernel.Event.t_EventKind with
      | Hs_sophron_kernel.Event.EventKind_Interrupt { Hs_sophron_kernel.Event.f_irq = irq } ->
        (match
            Hs_sophron_kernel.Config.impl_2__irq_index v_N self.f_config irq
            <:
            Core_models.Option.t_Option usize
          with
          | Core_models.Option.Option_Some index ->
            let masked:bool = (self.f_masked_irqs &. (bit index <: u32) <: u32) <>. mk_u32 0 in
            if masked
            then
              Core_models.Option.Option_Some
              (Hs_sophron_kernel.Event.ContractViolation_MaskedIrq
                <:
                Hs_sophron_kernel.Event.t_ContractViolation)
              <:
              Core_models.Option.t_Option Hs_sophron_kernel.Event.t_ContractViolation
            else
              Core_models.Option.Option_None
              <:
              Core_models.Option.t_Option Hs_sophron_kernel.Event.t_ContractViolation
          | _ ->
            Core_models.Option.Option_Some
            (Hs_sophron_kernel.Event.ContractViolation_UnknownIrq
              <:
              Hs_sophron_kernel.Event.t_ContractViolation)
            <:
            Core_models.Option.t_Option Hs_sophron_kernel.Event.t_ContractViolation)
      | _ ->
        Core_models.Option.Option_None
        <:
        Core_models.Option.t_Option Hs_sophron_kernel.Event.t_ContractViolation

let impl__find_contract_violation
      (v_N: usize)
      (self: t_Kernel v_N)
      (event: Hs_sophron_kernel.Event.t_Event)
    : Core_models.Option.t_Option Hs_sophron_kernel.Event.t_ContractViolation =
  match event.Hs_sophron_kernel.Event.f_kind <: Hs_sophron_kernel.Event.t_EventKind with
  | Hs_sophron_kernel.Event.EventKind_Boot { Hs_sophron_kernel.Event.f_device_id = _ } ->
    if self.f_booted
    then
      Core_models.Option.Option_Some
      (Hs_sophron_kernel.Event.ContractViolation_SecondBoot
        <:
        Hs_sophron_kernel.Event.t_ContractViolation)
      <:
      Core_models.Option.t_Option Hs_sophron_kernel.Event.t_ContractViolation
    else
      Core_models.Option.Option_None
      <:
      Core_models.Option.t_Option Hs_sophron_kernel.Event.t_ContractViolation
  | _ ->
    if ~.self.f_booted
    then
      Core_models.Option.Option_Some
      (Hs_sophron_kernel.Event.ContractViolation_EventBeforeBoot
        <:
        Hs_sophron_kernel.Event.t_ContractViolation)
      <:
      Core_models.Option.t_Option Hs_sophron_kernel.Event.t_ContractViolation
    else
      if event.Hs_sophron_kernel.Event.f_time_us <. self.f_last_time_us
      then
        Core_models.Option.Option_Some
        (Hs_sophron_kernel.Event.ContractViolation_TimeWentBack
          <:
          Hs_sophron_kernel.Event.t_ContractViolation)
        <:
        Core_models.Option.t_Option Hs_sophron_kernel.Event.t_ContractViolation
      else impl__find_event_violation v_N self event.Hs_sophron_kernel.Event.f_kind

/// Gives the first time at which the task would have used more than its budget.
let impl__budget_alarm
      (v_N: usize)
      (self: t_Kernel v_N)
      (index: Hs_sophron_task.Abi.t_TaskIndex)
      (time_us: u64)
    : Core_models.Option.t_Option u64 =
  match impl__task_ref v_N self index <: Core_models.Option.t_Option t_TaskState with
  | Core_models.Option.Option_Some task ->
    (match
        Hs_sophron_kernel.Config.impl_2__task v_N self.f_config index
        <:
        Core_models.Option.t_Option Hs_sophron_kernel.Config.t_TaskConfig
      with
      | Core_models.Option.Option_Some config ->
        let remaining:u64 =
          Core_models.Num.impl_u64__saturating_sub config.Hs_sophron_kernel.Config.f_budget_us
            task.f_used_us
        in
        Core_models.Option.Option_Some
        (Core_models.Num.impl_u64__saturating_add (Core_models.Num.impl_u64__saturating_add time_us
                remaining
              <:
              u64)
            (mk_u64 1))
        <:
        Core_models.Option.t_Option u64
      | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option u64)
  | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option u64

/// Gives the time at which the running task reaches its period budget (SPH-KRN-053).
let impl_1__period_budget_alarm
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (time_us: u64)
    : Core_models.Option.t_Option u64 =
  match
    Hs_sophron_kernel.Config.impl_2__task v_N self.f_config task
    <:
    Core_models.Option.t_Option Hs_sophron_kernel.Config.t_TaskConfig
  with
  | Core_models.Option.Option_Some config ->
    (match
        Core_models.Slice.impl__get #t_PeriodState
          #usize
          (self.f_periods <: t_Slice t_PeriodState)
          (Hs_sophron_task.Abi.impl_TaskIndex__as_usize task <: usize)
        <:
        Core_models.Option.t_Option t_PeriodState
      with
      | Core_models.Option.Option_Some period ->
        let remaining:u64 =
          Core_models.Num.impl_u64__saturating_sub config
              .Hs_sophron_kernel.Config.f_period_budget_us
            period.f_used_us
        in
        Core_models.Option.Option_Some (Core_models.Num.impl_u64__saturating_add time_us remaining)
        <:
        Core_models.Option.t_Option u64
      | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option u64)
  | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option u64

/// Gives the earliest start of the next period of a throttled task (SPH-KRN-053).
let impl_1__next_period_start (v_N: usize) (self: t_Kernel v_N) : Core_models.Option.t_Option u64 =
  let next:Core_models.Option.t_Option u64 =
    Core_models.Option.Option_None <: Core_models.Option.t_Option u64
  in
  Rust_primitives.Hax.Folds.fold_range (mk_u8 0)
    self.f_config.Hs_sophron_kernel.Config.f_task_count
    (fun next temp_1_ ->
        let next:Core_models.Option.t_Option u64 = next in
        let _:u8 = temp_1_ in
        true)
    next
    (fun next index ->
        let next:Core_models.Option.t_Option u64 = next in
        let index:u8 = index in
        let task:Hs_sophron_task.Abi.t_TaskIndex =
          Hs_sophron_task.Abi.TaskIndex index <: Hs_sophron_task.Abi.t_TaskIndex
        in
        if
          (self.f_throttled &. (Hs_sophron_task.Abi.impl_TaskIndex__bit task <: u32) <: u32) =.
          mk_u32 0
        then next
        else
          match
            Hs_sophron_kernel.Config.impl_2__task v_N self.f_config task,
            Core_models.Slice.impl__get #t_PeriodState
              #usize
              (self.f_periods <: t_Slice t_PeriodState)
              (Hs_sophron_task.Abi.impl_TaskIndex__as_usize task <: usize)
            <:
            (Core_models.Option.t_Option Hs_sophron_kernel.Config.t_TaskConfig &
              Core_models.Option.t_Option t_PeriodState)
          with
          | Core_models.Option.Option_Some config, Core_models.Option.Option_Some period ->
            let next:Core_models.Option.t_Option u64 =
              earliest next
                (Core_models.Option.Option_Some
                  (Core_models.Num.impl_u64__saturating_add period.f_start_us
                      config.Hs_sophron_kernel.Config.f_period_us
                    <:
                    u64)
                  <:
                  Core_models.Option.t_Option u64)
            in
            next
          | _ -> next)

/// Tells whether the kernel is halted.
let is_halted (v_N: usize) (kernel: t_Kernel v_N) : bool =
  match kernel.f_halted <: Core_models.Option.t_Option Hs_sophron_kernel.Event.t_HaltReason with
  | Core_models.Option.Option_Some _ -> true
  | _ -> false

/// Tells whether a step from `before` to `after` that gave `outcome` obeys the safe state rules of
/// SPH-PROC-059: a halted kernel stays halted, the outcome commands the safe state exactly when the
/// kernel is halted after the step, and the outcome is then [`Outcome::SAFE`].
let obeys_safe_state
      (v_N: usize)
      (before after: t_Kernel v_N)
      (outcome: Hs_sophron_kernel.Event.t_Outcome)
    : bool =
  let halted:bool = is_halted v_N after in
  if is_halted v_N before && ~.halted
  then false
  else if halted then is_safe outcome else ~.outcome.Hs_sophron_kernel.Event.f_safe_state

/// Gives the state of task `task` in a task array, or `None` outside the array.
let task_at (v_N: usize) (tasks: t_Array t_TaskState v_N) (task: u8)
    : Core_models.Option.t_Option t_TaskState =
  match
    Core_models.Slice.impl__get #t_TaskState
      #usize
      (tasks <: t_Slice t_TaskState)
      (Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve task <: usize)
    <:
    Core_models.Option.t_Option t_TaskState
  with
  | Core_models.Option.Option_Some state ->
    Core_models.Option.Option_Some state <: Core_models.Option.t_Option t_TaskState
  | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option t_TaskState

/// Gives the receiver of the last request of task `task`: the only receiver whose `queued` and
/// `serving` masks can hold the task.
let peer_of (v_N: usize) (tasks: t_Array t_TaskState v_N) (task: u8) : u8 =
  match task_at v_N tasks task <: Core_models.Option.t_Option t_TaskState with
  | Core_models.Option.Option_Some state -> state.f_outgoing.f_to.Hs_sophron_task.Abi._0
  | _ -> mk_u8 0

/// Gives the state that [`Kernel::task`] reads for task `index`: the state of a task of the
/// configuration, or `None`.
let task_of (v_N: usize) (kernel: t_Kernel v_N) (index: Hs_sophron_task.Abi.t_TaskIndex)
    : Core_models.Option.t_Option t_TaskState =
  if index.Hs_sophron_task.Abi._0 >=. kernel.f_config.Hs_sophron_kernel.Config.f_task_count
  then Core_models.Option.Option_None <: Core_models.Option.t_Option t_TaskState
  else task_at v_N kernel.f_tasks index.Hs_sophron_task.Abi._0

/// Gives a copy of the state of a task of the configuration, or `None` outside it. A phase
/// computes the next state from the copy and stores it with [`Kernel::set_task`]: no borrow of
/// the kernel state leaves the phase, so hax extracts each phase as a function from state to
/// state (SPH-PROC-059).
let impl__task (v_N: usize) (self: t_Kernel v_N) (index: Hs_sophron_task.Abi.t_TaskIndex)
    : Prims.Pure (Core_models.Option.t_Option t_TaskState)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option t_TaskState = result in
          result == (task_of v_N self index <: Core_models.Option.t_Option t_TaskState)) =
  match impl__task_ref v_N self index <: Core_models.Option.t_Option t_TaskState with
  | Core_models.Option.Option_Some state ->
    Core_models.Option.Option_Some state <: Core_models.Option.t_Option t_TaskState
  | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option t_TaskState

/// Tells whether [`Kernel::set_task`] of `state` for task `index` moved the kernel from `before`
/// to `after`: it changed the state of that task when the task is in the configuration and in the
/// array, and changed nothing else.
let task_set
      (v_N: usize)
      (before after: t_Kernel v_N)
      (index: Hs_sophron_task.Abi.t_TaskIndex)
      (state: t_TaskState)
    : Hax_lib.Prop.t_Prop =
  let stored:bool =
    index.Hs_sophron_task.Abi._0 <. before.f_config.Hs_sophron_kernel.Config.f_task_count &&
    (Core_models.Convert.f_from #usize
        #u8
        #FStar.Tactics.Typeclasses.solve
        index.Hs_sophron_task.Abi._0
      <:
      usize) <.
    v_N
  in
  after.f_config == before.f_config /\ after.f_waits == before.f_waits /\
  after.f_running == before.f_running /\ after.f_halted == before.f_halted /\
  (forall (task: u8).
      let expected:Core_models.Option.t_Option t_TaskState =
        if stored && task =. index.Hs_sophron_task.Abi._0
        then Core_models.Option.Option_Some state <: Core_models.Option.t_Option t_TaskState
        else task_at v_N before.f_tasks task
      in
      (task_at v_N after.f_tasks task <: Core_models.Option.t_Option t_TaskState) == expected)

/// Stores the state of a task of the configuration. A task outside it changes nothing.
let impl__set_task
      (v_N: usize)
      (self: t_Kernel v_N)
      (index: Hs_sophron_task.Abi.t_TaskIndex)
      (state: t_TaskState)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          task_set v_N self self_e_future index state) =
  let at:usize = Hs_sophron_task.Abi.impl_TaskIndex__as_usize index in
  if
    index.Hs_sophron_task.Abi._0 >=. self.f_config.Hs_sophron_kernel.Config.f_task_count ||
    at >=. v_N
  then self
  else
    let self:t_Kernel v_N =
      {
        self with
        f_tasks = Rust_primitives.Hax.Monomorphized_update_at.update_at_usize self.f_tasks at state
      }
      <:
      t_Kernel v_N
    in
    let _:Prims.unit = () in
    self

/// Tells whether a store of `state` for task `index` keeps the peer of each task: the state names
/// the receiver that the stored task named. The lemma after it gives the peers after
/// [`Kernel::set_task`].
let keeps_peer
      (v_N: usize)
      (kernel: t_Kernel v_N)
      (index: Hs_sophron_task.Abi.t_TaskIndex)
      (state: t_TaskState)
    : bool =
  match task_of v_N kernel index <: Core_models.Option.t_Option t_TaskState with
  | Core_models.Option.Option_Some old -> old.f_outgoing.f_to =. state.f_outgoing.f_to
  | _ -> true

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

/// Tells whether `found` is the task of the lowest set bit of `mask` among the tasks below
/// `done`, or `None` when no task below `done` has its bit set (SPH-KRN-004).
let picks_below
      (v_N: usize)
      (kernel: t_Kernel v_N)
      (mask: u32)
      (found: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex)
      (done: u8)
    : Hax_lib.Prop.t_Prop =
  match found <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex with
  | Core_models.Option.Option_Some task ->
    b2t
    ((task.Hs_sophron_task.Abi._0 <. done <: bool) &&
      (task.Hs_sophron_task.Abi._0 <. kernel.f_config.Hs_sophron_kernel.Config.f_task_count <: bool) &&
      (Hs_sophron_task.Abi.task_has_bit mask task.Hs_sophron_task.Abi._0 <: bool)) /\
    (forall (other: u8).
        b2t (other <. task.Hs_sophron_task.Abi._0 <: bool) ==>
        b2t (~.(Hs_sophron_task.Abi.task_has_bit mask other <: bool) <: bool))
  | _ ->
    forall (other: u8).
      b2t (other <. done <: bool) ==>
      b2t (~.(Hs_sophron_task.Abi.task_has_bit mask other <: bool) <: bool)

/// Tells whether [`Kernel::highest`] gave the task of the configuration with the lowest set bit
/// of `mask`, or `None` when the mask holds no task of the configuration.
let picks
      (v_N: usize)
      (kernel: t_Kernel v_N)
      (mask: u32)
      (found: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex)
    : Hax_lib.Prop.t_Prop =
  picks_below v_N kernel mask found kernel.f_config.Hs_sophron_kernel.Config.f_task_count

/// Gives the task of the configuration with the lowest set bit of a mask: the task with the
/// highest priority (SPH-KRN-004), or `None` when the mask holds no task of the configuration.
/// The function looks at the bit of each task from task 0, and does not call
/// `trailing_zeros`, because the F\\* library of the hax pin gives no model of `trailing_zeros`
/// (SPH-PROC-059).
let impl__highest (v_N: usize) (self: t_Kernel v_N) (mask: u32)
    : Prims.Pure (Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex = result in
          picks v_N self mask result) =
  let found:Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex =
    Core_models.Option.Option_None <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex
  in
  if mask =. mk_u32 0
  then found
  else
    Rust_primitives.Hax.Folds.fold_range (mk_u8 0)
      self.f_config.Hs_sophron_kernel.Config.f_task_count
      (fun found index ->
          let found:Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex = found in
          let index:u8 = index in
          picks_below v_N self mask found index)
      found
      (fun found index ->
          let found:Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex = found in
          let index:u8 = index in
          let first:bool =
            Core_models.Option.impl__is_none #Hs_sophron_task.Abi.t_TaskIndex found &&
            (mask &.
              (Hs_sophron_task.Abi.impl_TaskIndex__bit (Hs_sophron_task.Abi.TaskIndex index
                    <:
                    Hs_sophron_task.Abi.t_TaskIndex)
                <:
                u32)
              <:
              u32) <>.
            mk_u32 0
          in
          if first
          then
            let found:Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex =
              Core_models.Option.Option_Some
              (Hs_sophron_task.Abi.TaskIndex index <: Hs_sophron_task.Abi.t_TaskIndex)
              <:
              Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex
            in
            found
          else found)

/// Tells whether task `task` obeys the wait rule at its peer (SPH-PROC-059): a task of the
/// configuration is in exactly one of `runnable`, `receiving`, `stopped`, the `queued` mask of its
/// peer and the `serving` mask of its peer; a task outside the configuration is in none of them;
/// and an accepting task is receiving.
let waits_at_peer
      (v_N: usize)
      (config: Hs_sophron_kernel.Config.t_Config v_N)
      (waits: t_Waits v_N)
      (tasks: t_Array t_TaskState v_N)
      (task: u8)
    : bool =
  let peer:Hs_sophron_task.Abi.t_TaskIndex =
    Hs_sophron_task.Abi.TaskIndex (peer_of v_N tasks task) <: Hs_sophron_task.Abi.t_TaskIndex
  in
  let runnable:bool = Hs_sophron_task.Abi.task_has_bit waits.f_runnable task in
  let receiving:bool = Hs_sophron_task.Abi.task_has_bit waits.f_receiving task in
  let stopped:bool = Hs_sophron_task.Abi.task_has_bit waits.f_stopped task in
  let queued:bool =
    Hs_sophron_task.Abi.task_has_bit (impl_1__queued_to v_N waits peer <: u32) task
  in
  let serving:bool =
    Hs_sophron_task.Abi.task_has_bit (impl_1__served_by v_N waits peer <: u32) task
  in
  let accepting:bool =
    ~.(Hs_sophron_task.Abi.task_has_bit waits.f_accepting task <: bool) || receiving
  in
  if task >=. config.Hs_sophron_kernel.Config.f_task_count
  then
    let none:bool = ~.(runnable || receiving || stopped) in
    none && ~.(queued || serving) && accepting
  else one_of_five runnable receiving stopped queued serving && accepting

/// Tells whether a task in the `queued` or the `serving` mask of receiver `receiver` names that
/// receiver in its request, so that it waits on no other receiver (SPH-PROC-059).
let waits_on_peer
      (v_N: usize)
      (waits: t_Waits v_N)
      (tasks: t_Array t_TaskState v_N)
      (receiver task: u8)
    : bool =
  let at:Hs_sophron_task.Abi.t_TaskIndex =
    Hs_sophron_task.Abi.TaskIndex receiver <: Hs_sophron_task.Abi.t_TaskIndex
  in
  let waiting:bool =
    Hs_sophron_task.Abi.task_has_bit (impl_1__queued_to v_N waits at <: u32) task ||
    Hs_sophron_task.Abi.task_has_bit (impl_1__served_by v_N waits at <: u32) task
  in
  ~.waiting || (peer_of v_N tasks task <: u8) =. receiver

[@@ "opaque_to_smt"]

/// The wait rule of the kernel state (SPH-PROC-059): each task is in exactly one wait state at its
/// peer and waits on no other receiver, and the running task is not stopped. The predicate is
/// opaque; the lemmas after it give each rule that a phase needs.
let holds
      (v_N: usize)
      (config: Hs_sophron_kernel.Config.t_Config v_N)
      (waits: t_Waits v_N)
      (running: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex)
      (tasks: t_Array t_TaskState v_N)
    : Hax_lib.Prop.t_Prop =
  (forall (task: u8). b2t (waits_at_peer v_N config waits tasks task <: bool)) /\
  (forall (receiver: u8).
      forall (task: u8). b2t (waits_on_peer v_N waits tasks receiver task <: bool)) /\
  b2t (running_ok v_N config waits running <: bool)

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

[@@ "opaque_to_smt"]

/// The invariant of the kernel state that each phase of the step keeps (SPH-PROC-059): the
/// configuration has a valid task count and no send permission outside it, and the state obeys the
/// wait rule [`holds`].
let inv (v_N: usize) (kernel: t_Kernel v_N) : Hax_lib.Prop.t_Prop =
  b2t (Hs_sophron_kernel.Config.count_ok v_N kernel.f_config <: bool) /\
  Hs_sophron_kernel.Config.sends_ok v_N kernel.f_config /\
  holds v_N kernel.f_config kernel.f_waits kernel.f_running kernel.f_tasks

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

/// Tells whether two kernel states agree on each part that the invariant reads: the
/// configuration, the wait states, the running task and the task states.
let same_state (v_N: usize) (first second: t_Kernel v_N) : Hax_lib.Prop.t_Prop =
  first.f_config == second.f_config /\ first.f_waits == second.f_waits /\
  first.f_running == second.f_running /\ first.f_tasks == second.f_tasks

/// Masks every interrupt that a task owns (SPH-KRN-061).
let impl__mask_owned_irqs (v_N: usize) (self: t_Kernel v_N) (task: Hs_sophron_task.Abi.t_TaskIndex)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          same_state v_N self self_e_future) =
  let before:t_Kernel v_N =
    Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
  in
  Rust_primitives.Hax.Folds.fold_range_cf (mk_usize 0)
    (Core_models.Convert.f_from #usize
        #u8
        #FStar.Tactics.Typeclasses.solve
        self.f_config.Hs_sophron_kernel.Config.f_irq_count
      <:
      usize)
    (fun self temp_1_ ->
        let self:t_Kernel v_N = self in
        let _:usize = temp_1_ in
        same_state v_N before self)
    self
    (fun self index ->
        let self:t_Kernel v_N = self in
        let index:usize = index in
        match
          Core_models.Slice.impl__get #Hs_sophron_kernel.Config.t_IrqConfig
            #usize
            (self.f_config.Hs_sophron_kernel.Config.f_irqs
              <:
              t_Slice Hs_sophron_kernel.Config.t_IrqConfig)
            index
          <:
          Core_models.Option.t_Option Hs_sophron_kernel.Config.t_IrqConfig
        with
        | Core_models.Option.Option_Some entry ->
          if entry.Hs_sophron_kernel.Config.f_owner =. task <: bool
          then
            let self:t_Kernel v_N =
              { self with f_masked_irqs = self.f_masked_irqs |. (bit index <: u32) } <: t_Kernel v_N
            in
            Core_models.Ops.Control_flow.ControlFlow_Continue self
            <:
            Core_models.Ops.Control_flow.t_ControlFlow (Prims.unit & t_Kernel v_N) (t_Kernel v_N)
          else
            Core_models.Ops.Control_flow.ControlFlow_Continue self
            <:
            Core_models.Ops.Control_flow.t_ControlFlow (Prims.unit & t_Kernel v_N) (t_Kernel v_N)
        | _ ->
          Core_models.Ops.Control_flow.ControlFlow_Break ((), self <: (Prims.unit & t_Kernel v_N))
          <:
          Core_models.Ops.Control_flow.t_ControlFlow (Prims.unit & t_Kernel v_N) (t_Kernel v_N))

/// Stores the period accounting of the task of `at`. An index outside the capacity changes
/// nothing.
let impl_1__set_period (v_N: usize) (self: t_Kernel v_N) (at: usize) (period: t_PeriodState)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          same_state v_N self self_e_future /\ self_e_future.f_halted == self.f_halted) =
  if at >=. v_N
  then self
  else
    let self:t_Kernel v_N =
      {
        self with
        f_periods
        =
        Rust_primitives.Hax.Monomorphized_update_at.update_at_usize self.f_periods at period
      }
      <:
      t_Kernel v_N
    in
    let _:Prims.unit = () in
    self

/// Charges `elapsed` microseconds to the period use of `task` (SPH-KRN-052).
let impl_1__charge_period
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (elapsed: u64)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          same_state v_N self self_e_future /\ self_e_future.f_halted == self.f_halted) =
  match
    Core_models.Slice.impl__get #t_PeriodState
      #usize
      (self.f_periods <: t_Slice t_PeriodState)
      (Hs_sophron_task.Abi.impl_TaskIndex__as_usize task <: usize)
    <:
    Core_models.Option.t_Option t_PeriodState
  with
  | Core_models.Option.Option_Some period ->
    let period:t_PeriodState = period in
    impl_1__set_period v_N
      self
      (Hs_sophron_task.Abi.impl_TaskIndex__as_usize task <: usize)
      ({
          period with
          f_used_us = Core_models.Num.impl_u64__saturating_add period.f_used_us elapsed <: u64
        }
        <:
        t_PeriodState)
  | _ -> self

/// Tells whether a request can move from `sender` to `receiver`: both are tasks of the
/// configuration and the request of the sender names the receiver (the precondition of
/// [`Kernel::deliver_request`] in a state that obeys the invariant).
let deliverable
      (v_N: usize)
      (kernel: t_Kernel v_N)
      (sender receiver: Hs_sophron_task.Abi.t_TaskIndex)
    : bool =
  let count:u8 = kernel.f_config.Hs_sophron_kernel.Config.f_task_count in
  sender.Hs_sophron_task.Abi._0 <. count && receiver.Hs_sophron_task.Abi._0 <. count &&
  (peer_of v_N kernel.f_tasks sender.Hs_sophron_task.Abi._0 <: u8) =.
  receiver.Hs_sophron_task.Abi._0

/// Tells whether a state that obeys the invariant can move a request from `sender` to
/// `receiver`.
let deliverable_if
      (v_N: usize)
      (kernel: t_Kernel v_N)
      (sender receiver: Hs_sophron_task.Abi.t_TaskIndex)
    : Hax_lib.Prop.t_Prop = inv v_N kernel ==> b2t (deliverable v_N kernel sender receiver <: bool)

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

/// Tells whether task `task` is stopped.
let is_stopped (v_N: usize) (kernel: t_Kernel v_N) (task: Hs_sophron_task.Abi.t_TaskIndex) : bool =
  Hs_sophron_task.Abi.task_has_bit kernel.f_waits.f_stopped task.Hs_sophron_task.Abi._0

/// Tells whether each task other than `task` that was stopped before is stopped after.
let others_stay_stopped
      (v_N: usize)
      (before after: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
    : Hax_lib.Prop.t_Prop =
  forall (other: u8).
    b2t
    ((other <>. task.Hs_sophron_task.Abi._0 <: bool) &&
      (Hs_sophron_task.Abi.task_has_bit before.f_waits.f_stopped other <: bool)) ==>
    b2t (Hs_sophron_task.Abi.task_has_bit after.f_waits.f_stopped other <: bool)

/// Tells whether task `task` stays stopped from `before` to `after`, when the state obeys the
/// invariant and the task is stopped before.
let stays_stopped_if
      (v_N: usize)
      (before after: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
    : Hax_lib.Prop.t_Prop =
  inv v_N before /\ b2t (is_stopped v_N before task <: bool) ==>
  b2t (is_stopped v_N after task <: bool)

/// Tells whether task `task` is stopped after a phase that started from a state that obeys the
/// invariant, when the task is a task of the configuration (the contract of [`Kernel::stop_task`]).
let stopped_if (v_N: usize) (before after: t_Kernel v_N) (task: Hs_sophron_task.Abi.t_TaskIndex)
    : Hax_lib.Prop.t_Prop =
  inv v_N before /\
  b2t (task.Hs_sophron_task.Abi._0 <. before.f_config.Hs_sophron_kernel.Config.f_task_count <: bool) ==>
  b2t (is_stopped v_N after task <: bool)

/// Tells whether [`Kernel::stop_move`] obeys its rule: in a state that obeys the invariant, it
/// moved a task exactly when the task is in the configuration; the moved task is then stopped
/// when the state obeyed the invariant; and a task that is not moved leaves the state as it was.
let stop_moved
      (v_N: usize)
      (before after: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (moved: bool)
    : Hax_lib.Prop.t_Prop =
  let inside:bool =
    task.Hs_sophron_task.Abi._0 <. before.f_config.Hs_sophron_kernel.Config.f_task_count
  in
  (inv v_N before ==> b2t (moved =. inside <: bool)) /\
  (b2t moved ==> stopped_if v_N before after task) /\
  (b2t (~.moved <: bool) ==> same_state v_N before after)

/// Tells whether the task to run of an outcome is a task of the configuration that is not
/// stopped, or no task runs, when the step started from a state that obeys the invariant
/// (SPH-PROC-059).
let runs_if (v_N: usize) (before after: t_Kernel v_N) (outcome: Hs_sophron_kernel.Event.t_Outcome)
    : Hax_lib.Prop.t_Prop =
  inv v_N before ==>
  b2t (running_ok v_N after.f_config after.f_waits outcome.Hs_sophron_kernel.Event.f_run <: bool)

/// The safe outcome runs no task, so it obeys the rule of the task to run.
let lemma_safe_runs (v_N: usize) (before after: t_Kernel v_N)
    : Lemma (runs_if v_N before after Hs_sophron_kernel.Event.impl_Outcome__SAFE) = ()

/// Tells whether a decode that gave `decoded` and the validation of the configuration that the
/// kernel holds both accept it (SPH-KRN-004, SPH-KRN-007).
let accepted
      (v_N: usize)
      (kernel: t_Kernel v_N)
      (decoded: Core_models.Result.t_Result Prims.unit Hs_sophron_kernel.Config.t_ConfigError)
    : bool =
  match
    decoded <: Core_models.Result.t_Result Prims.unit Hs_sophron_kernel.Config.t_ConfigError
  with
  | Core_models.Result.Result_Ok () ->
    (match
        Hs_sophron_kernel.Config.impl_2__validate v_N kernel.f_config
        <:
        Core_models.Result.t_Result Prims.unit Hs_sophron_kernel.Config.t_ConfigError
      with
      | Core_models.Result.Result_Ok () -> true
      | _ -> false)
  | _ -> false

/// Tells whether a load gave a state that is not halted and obeys the invariant, for an accepted
/// configuration, and a halted state, for a refused one (SPH-PROC-059, SPH-KRN-089).
let booted (v_N: usize) (kernel: t_Kernel v_N) (accepted: bool) : Hax_lib.Prop.t_Prop =
  if accepted
  then b2t (~.(is_halted v_N kernel <: bool) <: bool) /\ inv v_N kernel
  else b2t (is_halted v_N kernel <: bool)

/// Tells whether a phase that moved the kernel from `before` to `after` kept the invariant
/// (SPH-PROC-059). Each phase states it as its contract, so that a phase needs no precondition and
/// the proof of each phase stands alone.
let keeps (v_N: usize) (before after: t_Kernel v_N) : Hax_lib.Prop.t_Prop =
  inv v_N before ==> inv v_N after

/// Completes the current system call of a task: the task becomes runnable with this result.
let impl__complete
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (result: Hs_sophron_task.Abi.t_SyscallReturn)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future /\ others_stay_stopped v_N self self_e_future task) =
  match impl__task v_N self task <: Core_models.Option.t_Option t_TaskState with
  | Core_models.Option.Option_Some state ->
    let before:t_Kernel v_N =
      Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
    in
    let next:t_TaskState =
      {
        state with
        f_result
        =
        Core_models.Option.Option_Some result
        <:
        Core_models.Option.t_Option Hs_sophron_task.Abi.t_SyscallReturn
      }
      <:
      t_TaskState
    in
    let self:t_Kernel v_N = impl__set_task v_N self task next in
    let mid:t_Kernel v_N =
      Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
    in
    let self:t_Kernel v_N =
      { self with f_waits = impl_1__clear v_N self.f_waits task state.f_outgoing.f_to }
      <:
      t_Kernel v_N
    in
    let between:t_Waits v_N = self.f_waits in
    let self:t_Kernel v_N =
      {
        self with
        f_waits
        =
        {
          self.f_waits with
          f_runnable
          =
          self.f_waits.f_runnable |. (Hs_sophron_task.Abi.impl_TaskIndex__bit task <: u32)
        }
        <:
        t_Waits v_N
      }
      <:
      t_Kernel v_N
    in
    let _:Prims.unit =
      lemma_set_task_keeps v_N before mid task next;
      lemma_task_set_peers v_N before mid task next;
      lemma_complete_keeps v_N mid self task between
    in
    self
  | _ -> self

/// Completes a receive: as [`Kernel::complete`], and a new activation starts (SPH-KRN-050).
let impl__complete_receive
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (result: Hs_sophron_task.Abi.t_SyscallReturn)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  let self:t_Kernel v_N = impl__complete v_N self task result in
  match impl__task v_N self task <: Core_models.Option.t_Option t_TaskState with
  | Core_models.Option.Option_Some state ->
    let before:t_Kernel v_N =
      Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
    in
    let next:t_TaskState = { state with f_used_us = mk_u64 0 } <: t_TaskState in
    let self:t_Kernel v_N = impl__set_task v_N self task next in
    let _:Prims.unit = lemma_set_task_keeps v_N before self task next in
    self
  | _ -> self

let impl__set_timer
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (timer: Core_models.Option.t_Option t_Timer)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  match impl__task v_N self task <: Core_models.Option.t_Option t_TaskState with
  | Core_models.Option.Option_Some state ->
    let before:t_Kernel v_N =
      Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
    in
    let next:t_TaskState = { state with f_timer = timer } <: t_TaskState in
    let self:t_Kernel v_N = impl__set_task v_N self task next in
    let _:Prims.unit = lemma_set_task_keeps v_N before self task next in
    impl__complete v_N
      self
      task
      (Hs_sophron_task.Abi.SyscallReturn_Done <: Hs_sophron_task.Abi.t_SyscallReturn)
  | _ -> self

/// Moves a task of the configuration to the stopped state, and gives true; gives false for a
/// task outside the configuration, and changes nothing. The task state drops its timer and its
/// result, and records the fault (SPH-KRN-061).
let impl__stop_move
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (kind: Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind)
    : Prims.Pure (t_Kernel v_N & bool)
      Prims.l_True
      (ensures
        fun temp_0_ ->
          let (self_e_future: t_Kernel v_N), (moved: bool) = temp_0_ in
          keeps v_N self self_e_future /\ stop_moved v_N self self_e_future task moved) =
  match impl__task v_N self task <: Core_models.Option.t_Option t_TaskState with
  | Core_models.Option.Option_Some state ->
    let before:t_Kernel v_N =
      Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
    in
    let next:t_TaskState =
      {
        state with
        f_timer = Core_models.Option.Option_None <: Core_models.Option.t_Option t_Timer;
        f_result
        =
        Core_models.Option.Option_None
        <:
        Core_models.Option.t_Option Hs_sophron_task.Abi.t_SyscallReturn;
        f_fault = kind
      }
      <:
      t_TaskState
    in
    let self:t_Kernel v_N = impl__set_task v_N self task next in
    let mid:t_Kernel v_N =
      Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
    in
    let self:t_Kernel v_N =
      { self with f_waits = impl_1__clear v_N self.f_waits task state.f_outgoing.f_to }
      <:
      t_Kernel v_N
    in
    let between:t_Waits v_N = self.f_waits in
    let self:t_Kernel v_N =
      {
        self with
        f_waits
        =
        {
          self.f_waits with
          f_stopped
          =
          self.f_waits.f_stopped |. (Hs_sophron_task.Abi.impl_TaskIndex__bit task <: u32)
        }
        <:
        t_Waits v_N
      }
      <:
      t_Kernel v_N
    in
    let self:t_Kernel v_N = { self with f_running = without self.f_running task } <: t_Kernel v_N in
    let _:Prims.unit =
      lemma_set_task_keeps v_N before mid task next;
      lemma_task_set_peers v_N before mid task next;
      lemma_inv_parts v_N before;
      Hs_sophron_kernel.Config.lemma_count_ok v_N before.f_config;
      lemma_stop_keeps v_N mid self task between;
      lemma_stopped_bit v_N between task
    in
    self, true <: (t_Kernel v_N & bool)
  | _ ->
    let _:Prims.unit =
      lemma_inv_parts v_N self;
      Hs_sophron_kernel.Config.lemma_count_ok v_N self.f_config
    in
    self, false <: (t_Kernel v_N & bool)

/// Moves a request from a waiting sender to the receiver: the sender waits for the reply, the
/// receiver gets the request, and the outcome transfers the payload.
let impl__deliver_request
      (v_N: usize)
      (self: t_Kernel v_N)
      (sender receiver: Hs_sophron_task.Abi.t_TaskIndex)
    : Prims.Pure (t_Kernel v_N)
      (requires deliverable_if v_N self sender receiver)
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  match impl__task v_N self sender <: Core_models.Option.t_Option t_TaskState with
  | Core_models.Option.Option_Some sender_state ->
    let before:t_Kernel v_N =
      Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
    in
    let outgoing:t_Outgoing = sender_state.f_outgoing in
    let request:Hs_sophron_task.Abi.t_Request =
      {
        Hs_sophron_task.Abi.f_sender
        =
        {
          Hs_sophron_task.Abi.f_index = sender;
          Hs_sophron_task.Abi.f_generation = sender_state.f_generation
        }
        <:
        Hs_sophron_task.Abi.t_TaskId;
        Hs_sophron_task.Abi.f_op = outgoing.f_op;
        Hs_sophron_task.Abi.f_len = outgoing.f_len
      }
      <:
      Hs_sophron_task.Abi.t_Request
    in
    let self:t_Kernel v_N =
      { self with f_waits = impl_1__clear v_N self.f_waits sender receiver } <: t_Kernel v_N
    in
    let between:t_Waits v_N = self.f_waits in
    let self:t_Kernel v_N =
      {
        self with
        f_waits
        =
        { self.f_waits with f_serving = impl_1__add v_N self.f_waits.f_serving receiver sender }
        <:
        t_Waits v_N
      }
      <:
      t_Kernel v_N
    in
    let _:Prims.unit = lemma_serve_keeps v_N before self sender receiver between in
    let served:t_Kernel v_N =
      Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
    in
    let self:t_Kernel v_N =
      {
        self with
        f_transfer
        =
        Core_models.Option.Option_Some
        ({
            Hs_sophron_kernel.Event.f_from = sender;
            Hs_sophron_kernel.Event.f_to = receiver;
            Hs_sophron_kernel.Event.f_len = outgoing.f_len
          }
          <:
          Hs_sophron_kernel.Event.t_Transfer)
        <:
        Core_models.Option.t_Option Hs_sophron_kernel.Event.t_Transfer
      }
      <:
      t_Kernel v_N
    in
    let _:Prims.unit = lemma_frame_keeps v_N served self in
    impl__complete_receive v_N
      self
      receiver
      (Hs_sophron_task.Abi.SyscallReturn_Request request <: Hs_sophron_task.Abi.t_SyscallReturn)
  | _ -> self

/// Releases each task that waits to send to `failed` or for its reply (SPH-KRN-042).
let impl__release_clients
      (v_N: usize)
      (self: t_Kernel v_N)
      (failed: Hs_sophron_task.Abi.t_TaskIndex)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future /\ stays_stopped_if v_N self self_e_future failed) =
  let clients:u32 =
    (impl_1__queued_to v_N self.f_waits failed <: u32) |.
    (impl_1__served_by v_N self.f_waits failed <: u32)
  in
  let before:t_Kernel v_N =
    Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
  in
  let _:Prims.unit = lemma_stopped_not_client v_N self failed in
  let self:t_Kernel v_N =
    Rust_primitives.Hax.Folds.fold_range (mk_u8 0)
      self.f_config.Hs_sophron_kernel.Config.f_task_count
      (fun self temp_1_ ->
          let self:t_Kernel v_N = self in
          let _:u8 = temp_1_ in
          keeps v_N before self /\ stays_stopped_if v_N before self failed /\
          (inv v_N before /\ b2t (is_stopped v_N before failed <: bool) ==>
            b2t
            (~.(Hs_sophron_task.Abi.task_has_bit clients failed.Hs_sophron_task.Abi._0 <: bool)
              <:
              bool)))
      self
      (fun self index ->
          let self:t_Kernel v_N = self in
          let index:u8 = index in
          let index:Hs_sophron_task.Abi.t_TaskIndex =
            Hs_sophron_task.Abi.TaskIndex index <: Hs_sophron_task.Abi.t_TaskIndex
          in
          let waits:bool =
            (clients &. (Hs_sophron_task.Abi.impl_TaskIndex__bit index <: u32) <: u32) <>. mk_u32 0
          in
          if waits
          then
            let self:t_Kernel v_N =
              impl__complete v_N
                self
                index
                (Hs_sophron_task.Abi.SyscallReturn_ReceiverFailed
                  <:
                  Hs_sophron_task.Abi.t_SyscallReturn)
            in
            self
          else self)
  in
  self

/// Stops a task: it can no longer act (SPH-KRN-061).
let impl__stop_task
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (kind: Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future /\ stopped_if v_N self self_e_future task) =
  let before:t_Kernel v_N =
    Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
  in
  let (tmp0: t_Kernel v_N), (out: bool) = impl__stop_move v_N self task kind in
  let self:t_Kernel v_N = tmp0 in
  if ~.out
  then self
  else
    let moved:t_Kernel v_N =
      Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
    in
    let self:t_Kernel v_N = impl__mask_owned_irqs v_N self task in
    let _:Prims.unit = lemma_inv_same v_N moved self in
    impl__release_clients v_N self task

let impl__halt (v_N: usize) (self: t_Kernel v_N) (reason: Hs_sophron_kernel.Event.t_HaltReason)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  let before:t_Kernel v_N =
    Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
  in
  let self:t_Kernel v_N =
    if Core_models.Option.impl__is_none #Hs_sophron_kernel.Event.t_HaltReason self.f_halted
    then
      let self:t_Kernel v_N =
        {
          self with
          f_halted
          =
          Core_models.Option.Option_Some reason
          <:
          Core_models.Option.t_Option Hs_sophron_kernel.Event.t_HaltReason
        }
        <:
        t_Kernel v_N
      in
      self
    else self
  in
  let _:Prims.unit = lemma_inv_same v_N before self in
  self

/// Charges the time since the previous event to the task that ran (SPH-KRN-050).
let impl__charge_running (v_N: usize) (self: t_Kernel v_N) (time_us: u64)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  let elapsed:u64 = Core_models.Num.impl_u64__saturating_sub time_us self.f_last_time_us in
  let start:t_Kernel v_N =
    Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
  in
  let self:t_Kernel v_N = { self with f_last_time_us = time_us } <: t_Kernel v_N in
  match self.f_running <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex with
  | Core_models.Option.Option_Some running ->
    let self:t_Kernel v_N = impl_1__charge_period v_N self running elapsed in
    let _:Prims.unit = lemma_inv_same v_N start self in
    (match impl__task v_N self running <: Core_models.Option.t_Option t_TaskState with
      | Core_models.Option.Option_Some task ->
        let before:t_Kernel v_N =
          Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
        in
        let next:t_TaskState =
          { task with f_used_us = Core_models.Num.impl_u64__saturating_add task.f_used_us elapsed }
          <:
          t_TaskState
        in
        let self:t_Kernel v_N = impl__set_task v_N self running next in
        let _:Prims.unit = lemma_set_task_keeps v_N before self running next in
        self
      | _ -> self)
  | _ ->
    let _:Prims.unit = lemma_inv_same v_N start self in
    self

/// Marks the kernel booted, masks each interrupt (SPH-KRN-011) and keeps the device ID
/// (SPH-KRN-085).
let impl__boot
      (v_N: usize)
      (self: t_Kernel v_N)
      (device_id: Core_models.Option.t_Option Hs_sophron_task.Abi.t_DeviceId)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  let before:t_Kernel v_N =
    Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
  in
  let self:t_Kernel v_N = { self with f_booted = true } <: t_Kernel v_N in
  let self:t_Kernel v_N =
    { self with f_masked_irqs = Core_models.Num.impl_u32__MAX } <: t_Kernel v_N
  in
  let self:t_Kernel v_N = { self with f_device_id = device_id } <: t_Kernel v_N in
  let _:Prims.unit = lemma_inv_same v_N before self in
  self

/// Selects the task to run and builds the outcome (SPH-KRN-010, SPH-KRN-022, SPH-KRN-053).
/// Task `n` has priority `n` (SPH-KRN-004), so the runnable task with the lowest index that is
/// not throttled runs.
let impl__decide (v_N: usize) (self: t_Kernel v_N) (time_us: u64)
    : Prims.Pure (t_Kernel v_N & Hs_sophron_kernel.Event.t_Outcome)
      Prims.l_True
      (ensures
        fun temp_0_ ->
          let (self_e_future: t_Kernel v_N), (outcome: Hs_sophron_kernel.Event.t_Outcome) =
            temp_0_
          in
          b2t (~.outcome.Hs_sophron_kernel.Event.f_safe_state <: bool) /\
          self_e_future.f_halted == self.f_halted /\ keeps v_N self self_e_future /\
          runs_if v_N self self_e_future outcome) =
  let eligible:u32 = self.f_waits.f_runnable &. (~.self.f_throttled <: u32) in
  let selected:Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex =
    impl__highest v_N self eligible
  in
  let before:t_Kernel v_N =
    Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
  in
  let self:t_Kernel v_N = { self with f_running = selected } <: t_Kernel v_N in
  let _:Prims.unit = lemma_decide_run v_N before self eligible selected in
  let result:Core_models.Option.t_Option Hs_sophron_task.Abi.t_SyscallReturn =
    Core_models.Option.Option_None
    <:
    Core_models.Option.t_Option Hs_sophron_task.Abi.t_SyscallReturn
  in
  let budget_alarm:Core_models.Option.t_Option u64 =
    Core_models.Option.Option_None <: Core_models.Option.t_Option u64
  in
  let
  (budget_alarm: Core_models.Option.t_Option u64),
  (result: Core_models.Option.t_Option Hs_sophron_task.Abi.t_SyscallReturn),
  (self: t_Kernel v_N) =
    match selected <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex with
    | Core_models.Option.Option_Some index ->
      let budget_alarm:Core_models.Option.t_Option u64 =
        earliest (impl__budget_alarm v_N self index time_us <: Core_models.Option.t_Option u64)
          (impl_1__period_budget_alarm v_N self index time_us <: Core_models.Option.t_Option u64)
      in
      (match impl__task v_N self index <: Core_models.Option.t_Option t_TaskState with
        | Core_models.Option.Option_Some task ->
          let result:Core_models.Option.t_Option Hs_sophron_task.Abi.t_SyscallReturn =
            task.f_result
          in
          let chosen:t_Kernel v_N =
            Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
          in
          let next:t_TaskState =
            {
              task with
              f_result
              =
              Core_models.Option.Option_None
              <:
              Core_models.Option.t_Option Hs_sophron_task.Abi.t_SyscallReturn
            }
            <:
            t_TaskState
          in
          let self:t_Kernel v_N = impl__set_task v_N self index next in
          let _:Prims.unit = lemma_set_task_keeps v_N chosen self index next in
          budget_alarm, result, self
          <:
          (Core_models.Option.t_Option u64 &
            Core_models.Option.t_Option Hs_sophron_task.Abi.t_SyscallReturn &
            t_Kernel v_N)
        | _ ->
          budget_alarm, result, self
          <:
          (Core_models.Option.t_Option u64 &
            Core_models.Option.t_Option Hs_sophron_task.Abi.t_SyscallReturn &
            t_Kernel v_N))
    | _ ->
      budget_alarm, result, self
      <:
      (Core_models.Option.t_Option u64 &
        Core_models.Option.t_Option Hs_sophron_task.Abi.t_SyscallReturn &
        t_Kernel v_N)
  in
  let task_alarms:Core_models.Option.t_Option u64 =
    earliest (impl__next_timer v_N self <: Core_models.Option.t_Option u64)
      (impl_1__next_period_start v_N self <: Core_models.Option.t_Option u64)
  in
  let hax_temp_output:Hs_sophron_kernel.Event.t_Outcome =
    {
      Hs_sophron_kernel.Event.f_run = selected;
      Hs_sophron_kernel.Event.f_result = result;
      Hs_sophron_kernel.Event.f_transfer = self.f_transfer;
      Hs_sophron_kernel.Event.f_alarm_us = earliest task_alarms budget_alarm;
      Hs_sophron_kernel.Event.f_masked_irqs = self.f_masked_irqs;
      Hs_sophron_kernel.Event.f_reset = self.f_reset;
      Hs_sophron_kernel.Event.f_safe_state = false
    }
    <:
    Hs_sophron_kernel.Event.t_Outcome
  in
  self, hax_temp_output <: (t_Kernel v_N & Hs_sophron_kernel.Event.t_Outcome)

/// Starts the current period of each task whose period ended, and lifts its throttle. Then
/// throttles each task that reached its period budget (SPH-KRN-052, SPH-KRN-053).
let impl_1__update_periods (v_N: usize) (self: t_Kernel v_N) (time_us: u64)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          self_e_future.f_halted == self.f_halted /\ keeps v_N self self_e_future) =
  let (throttled: u32):u32 = mk_u32 0 in
  let halted:Core_models.Option.t_Option Hs_sophron_kernel.Event.t_HaltReason = self.f_halted in
  let before:t_Kernel v_N =
    Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
  in
  let (self: t_Kernel v_N), (throttled: u32) =
    Rust_primitives.Hax.Folds.fold_range (mk_u8 0)
      self.f_config.Hs_sophron_kernel.Config.f_task_count
      (fun temp_0_ temp_1_ ->
          let (self: t_Kernel v_N), (throttled: u32) = temp_0_ in
          let _:u8 = temp_1_ in
          self.f_halted == halted /\ same_state v_N before self)
      (self, throttled <: (t_Kernel v_N & u32))
      (fun temp_0_ index ->
          let (self: t_Kernel v_N), (throttled: u32) = temp_0_ in
          let index:u8 = index in
          let task:Hs_sophron_task.Abi.t_TaskIndex =
            Hs_sophron_task.Abi.TaskIndex index <: Hs_sophron_task.Abi.t_TaskIndex
          in
          match
            Hs_sophron_kernel.Config.impl_2__task v_N self.f_config task
            <:
            Core_models.Option.t_Option Hs_sophron_kernel.Config.t_TaskConfig
          with
          | Core_models.Option.Option_Some config ->
            let (period_us: u64), (budget_us: u64) =
              config.Hs_sophron_kernel.Config.f_period_us,
              config.Hs_sophron_kernel.Config.f_period_budget_us
              <:
              (u64 & u64)
            in
            (match
                Core_models.Slice.impl__get #t_PeriodState
                  #usize
                  (self.f_periods <: t_Slice t_PeriodState)
                  (Hs_sophron_task.Abi.impl_TaskIndex__as_usize task <: usize)
                <:
                Core_models.Option.t_Option t_PeriodState
              with
              | Core_models.Option.Option_Some period ->
                let next:t_PeriodState = next_period period period_us time_us in
                let self:t_Kernel v_N =
                  impl_1__set_period v_N
                    self
                    (Hs_sophron_task.Abi.impl_TaskIndex__as_usize task <: usize)
                    next
                in
                if next.f_used_us >=. budget_us
                then
                  let throttled:u32 =
                    throttled |. (Hs_sophron_task.Abi.impl_TaskIndex__bit task <: u32)
                  in
                  self, throttled <: (t_Kernel v_N & u32)
                else self, throttled <: (t_Kernel v_N & u32)
              | _ -> self, throttled <: (t_Kernel v_N & u32))
          | _ -> self, throttled <: (t_Kernel v_N & u32))
  in
  let updated:t_Kernel v_N =
    Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
  in
  let self:t_Kernel v_N = { self with f_throttled = throttled } <: t_Kernel v_N in
  let _:Prims.unit =
    lemma_inv_same v_N before updated;
    lemma_inv_same v_N updated self
  in
  self

let impl_21: Core_models.Clone.t_Clone t_TaskState =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_22': Core_models.Marker.t_Copy t_TaskState

unfold
let impl_22 = impl_22'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_23': Core_models.Fmt.t_Debug t_TaskState

unfold
let impl_23 = impl_23'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_24': Core_models.Marker.t_StructuralPartialEq t_TaskState

unfold
let impl_24 = impl_24'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_25': Core_models.Cmp.t_PartialEq t_TaskState t_TaskState

unfold
let impl_25 = impl_25'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_26': Core_models.Cmp.t_Eq t_TaskState

unfold
let impl_26 = impl_26'

/// The boot state of SPH-KRN-011.
let impl_2__BOOT: t_TaskState =
  {
    f_pending = mk_u32 0;
    f_recv_mask = mk_u32 0;
    f_timer = Core_models.Option.Option_None <: Core_models.Option.t_Option t_Timer;
    f_used_us = mk_u64 0;
    f_generation = mk_u16 0;
    f_result
    =
    Core_models.Option.Option_None
    <:
    Core_models.Option.t_Option Hs_sophron_task.Abi.t_SyscallReturn;
    f_fault
    =
    Core_models.Option.Option_None <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind;
    f_outgoing = impl__NONE
  }
  <:
  t_TaskState

/// The kernel before a load: an empty configuration, the boot state of each task, and halted,
/// so that a boot event without a load commands the safe state (SPH-KRN-089). A kernel image
/// holds it in static memory, and loads the image table into it in place.
let impl__INITIAL (v_N: usize) : t_Kernel v_N =
  {
    f_config = Hs_sophron_kernel.Config.impl_2__EMPTY v_N;
    f_tasks = Rust_primitives.Hax.repeat impl_2__BOOT v_N;
    f_waits = impl_1__boot v_N (mk_u32 0);
    f_transfer
    =
    Core_models.Option.Option_None <: Core_models.Option.t_Option Hs_sophron_kernel.Event.t_Transfer;
    f_masked_irqs = Core_models.Num.impl_u32__MAX;
    f_running
    =
    Core_models.Option.Option_None <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex;
    f_last_time_us = mk_u64 0;
    f_booted = false;
    f_halted
    =
    Core_models.Option.Option_Some
    (Hs_sophron_kernel.Event.HaltReason_NotLoaded <: Hs_sophron_kernel.Event.t_HaltReason)
    <:
    Core_models.Option.t_Option Hs_sophron_kernel.Event.t_HaltReason;
    f_reset = mk_u32 0;
    f_periods = Rust_primitives.Hax.repeat impl__BOOT v_N;
    f_throttled = mk_u32 0;
    f_device_id
    =
    Core_models.Option.Option_None <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_DeviceId
  }
  <:
  t_Kernel v_N

/// Sets the task states, the wait states and the period accounting of the boot.
let impl__reset_task_states (v_N: usize) (self: t_Kernel v_N) : t_Kernel v_N =
  let self:t_Kernel v_N =
    { self with f_tasks = Rust_primitives.Hax.repeat impl_2__BOOT v_N } <: t_Kernel v_N
  in
  let self:t_Kernel v_N = { self with f_waits = impl_1__boot v_N (mk_u32 0) } <: t_Kernel v_N in
  let self:t_Kernel v_N =
    { self with f_periods = Rust_primitives.Hax.repeat impl__BOOT v_N } <: t_Kernel v_N
  in
  self

/// Sets each part of the kernel state but the configuration and the running task to its value
/// in [`Kernel::INITIAL`], with the kernel not halted (SPH-KRN-011). Each part is stored in
/// place, so that no kernel state is built on the stack (SPH-KRN-089). The stores are in three
/// functions of a few stores each: the F\* model of one long chain of stores on this record
/// grows too large to check (SPH-PROC-059).
let impl__reset_run_state (v_N: usize) (self: t_Kernel v_N) : t_Kernel v_N =
  let self:t_Kernel v_N = impl__reset_task_states v_N self in
  let self:t_Kernel v_N = impl__reset_masks v_N self in
  let self:t_Kernel v_N = impl__reset_clock v_N self in
  self

/// Sets the boot state of SPH-KRN-011 after a decode of the configuration that gave `decoded`,
/// then validates the configuration and sets the wait states of the boot. An error halts the
/// kernel and empties the configuration (SPH-KRN-004). The state is written in place, so that
/// no kernel state is built on the stack (SPH-KRN-089). The contract states both directions: an
/// accepted configuration gives a state that is not halted and obeys the invariant, and a
/// refused one gives a halted state (SPH-PROC-059).
let impl__boot_from
      (v_N: usize)
      (self: t_Kernel v_N)
      (decoded: Core_models.Result.t_Result Prims.unit Hs_sophron_kernel.Config.t_ConfigError)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          booted v_N self_e_future (accepted v_N self decoded <: bool)) =
  let self:t_Kernel v_N = impl__reset_run_state v_N self in
  let self:t_Kernel v_N =
    {
      self with
      f_running
      =
      Core_models.Option.Option_None <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex
    }
    <:
    t_Kernel v_N
  in
  match
    decoded <: Core_models.Result.t_Result Prims.unit Hs_sophron_kernel.Config.t_ConfigError
  with
  | Core_models.Result.Result_Err error ->
    let self:t_Kernel v_N =
      { self with f_config = Hs_sophron_kernel.Config.impl_2__EMPTY v_N } <: t_Kernel v_N
    in
    let self:t_Kernel v_N =
      {
        self with
        f_halted
        =
        Core_models.Option.Option_Some
        (Hs_sophron_kernel.Event.HaltReason_Config error <: Hs_sophron_kernel.Event.t_HaltReason)
        <:
        Core_models.Option.t_Option Hs_sophron_kernel.Event.t_HaltReason
      }
      <:
      t_Kernel v_N
    in
    self
  | _ ->
    let validated:Core_models.Result.t_Result Prims.unit Hs_sophron_kernel.Config.t_ConfigError =
      Hs_sophron_kernel.Config.impl_2__validate v_N self.f_config
    in
    match
      validated <: Core_models.Result.t_Result Prims.unit Hs_sophron_kernel.Config.t_ConfigError
    with
    | Core_models.Result.Result_Err error ->
      let self:t_Kernel v_N =
        { self with f_config = Hs_sophron_kernel.Config.impl_2__EMPTY v_N } <: t_Kernel v_N
      in
      let self:t_Kernel v_N =
        {
          self with
          f_halted
          =
          Core_models.Option.Option_Some
          (Hs_sophron_kernel.Event.HaltReason_Config error <: Hs_sophron_kernel.Event.t_HaltReason)
          <:
          Core_models.Option.t_Option Hs_sophron_kernel.Event.t_HaltReason
        }
        <:
        t_Kernel v_N
      in
      self
    | _ ->
      let self:t_Kernel v_N =
        {
          self with
          f_waits
          =
          impl_1__boot v_N (Hs_sophron_kernel.Config.impl_2__task_mask v_N self.f_config <: u32)
        }
        <:
        t_Kernel v_N
      in
      let _:Prims.unit = lemma_boot_inv v_N self in
      self

/// Loads the image table into this kernel in place: it decodes the configuration, validates it
/// and sets the boot state of SPH-KRN-011 (SPH-KRN-007, SPH-KRN-089). An invalid table halts the
/// kernel, so that the boot event commands the safe state (SPH-KRN-004). No kernel state and no
/// configuration is returned by value, so the load puts neither on the stack of the caller.
let impl__load (v_N: usize) (self: t_Kernel v_N) (table: t_Slice u8) : t_Kernel v_N =
  let
  (tmp0: Hs_sophron_kernel.Config.t_Config v_N),
  (out: Core_models.Result.t_Result Prims.unit Hs_sophron_kernel.Config.t_ConfigError) =
    Hs_sophron_kernel.Config.impl_2__decode v_N self.f_config table
  in
  let self:t_Kernel v_N = { self with f_config = tmp0 } <: t_Kernel v_N in
  let decoded:Core_models.Result.t_Result Prims.unit Hs_sophron_kernel.Config.t_ConfigError = out in
  let self:t_Kernel v_N = impl__boot_from v_N self decoded in
  self

/// Loads the configuration value `config` into this kernel in place, as [`Kernel::load`] does
/// for the image table that decodes to it (SPH-KRN-007).
let impl__load_config
      (v_N: usize)
      (self: t_Kernel v_N)
      (config: Hs_sophron_kernel.Config.t_Config v_N)
    : t_Kernel v_N =
  let self:t_Kernel v_N = { self with f_config = config } <: t_Kernel v_N in
  let self:t_Kernel v_N =
    impl__boot_from v_N
      self
      (Core_models.Result.Result_Ok (() <: Prims.unit)
        <:
        Core_models.Result.t_Result Prims.unit Hs_sophron_kernel.Config.t_ConfigError)
  in
  self

/// Gives the bits that end a receive with `mask` now, or `None`.
let impl_2__ready (self: t_TaskState) (mask: u32) : Core_models.Option.t_Option u32 =
  let ready:u32 = self.f_pending &. mask in
  if ready =. mk_u32 0
  then Core_models.Option.Option_None <: Core_models.Option.t_Option u32
  else Core_models.Option.Option_Some ready <: Core_models.Option.t_Option u32

/// Gives the state after a receive with `mask` takes its bits: the pending bits of the mask are
/// cleared.
let impl_2__without_pending (self: t_TaskState) (mask: u32) : t_TaskState =
  { self with f_pending = self.f_pending &. (~.mask <: u32) } <: t_TaskState

/// Handles a receive (SPH-KRN-024).
let impl__recv
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (mask: u32)
      (accept_requests: bool)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  match impl__task v_N self task <: Core_models.Option.t_Option t_TaskState with
  | Core_models.Option.Option_Some state ->
    let before:t_Kernel v_N =
      Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
    in
    (match impl_2__ready state mask <: Core_models.Option.t_Option u32 with
      | Core_models.Option.Option_Some bits ->
        let taken:t_TaskState = impl_2__without_pending state mask in
        let self:t_Kernel v_N = impl__set_task v_N self task taken in
        let _:Prims.unit = lemma_set_task_keeps v_N before self task taken in
        let self:t_Kernel v_N =
          impl__complete_receive v_N
            self
            task
            (Hs_sophron_task.Abi.SyscallReturn_Notified bits <: Hs_sophron_task.Abi.t_SyscallReturn)
        in
        self
      | _ ->
        let next:t_TaskState = { state with f_recv_mask = mask } <: t_TaskState in
        let self:t_Kernel v_N = impl__set_task v_N self task next in
        let _:Prims.unit =
          lemma_set_task_keeps v_N before self task next;
          lemma_task_set_peers v_N before self task next
        in
        let peer:Hs_sophron_task.Abi.t_TaskIndex = state.f_outgoing.f_to in
        if accept_requests
        then
          match
            impl__highest v_N self (impl_1__queued_to v_N self.f_waits task <: u32)
            <:
            Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex
          with
          | Core_models.Option.Option_Some sender ->
            let _:Prims.unit = lemma_queued_deliverable v_N self sender task in
            let self:t_Kernel v_N = impl__deliver_request v_N self sender task in
            self
          | _ ->
            let mid:t_Kernel v_N =
              Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
            in
            let self:t_Kernel v_N =
              { self with f_waits = impl_1__clear v_N self.f_waits task peer } <: t_Kernel v_N
            in
            let between:t_Waits v_N = self.f_waits in
            let self:t_Kernel v_N =
              {
                self with
                f_waits
                =
                {
                  self.f_waits with
                  f_receiving
                  =
                  self.f_waits.f_receiving |. (Hs_sophron_task.Abi.impl_TaskIndex__bit task <: u32)
                }
                <:
                t_Waits v_N
              }
              <:
              t_Kernel v_N
            in
            let self:t_Kernel v_N =
              if accept_requests
              then
                let self:t_Kernel v_N =
                  {
                    self with
                    f_waits
                    =
                    {
                      self.f_waits with
                      f_accepting
                      =
                      self.f_waits.f_accepting |.
                      (Hs_sophron_task.Abi.impl_TaskIndex__bit task <: u32)
                    }
                    <:
                    t_Waits v_N
                  }
                  <:
                  t_Kernel v_N
                in
                self
              else self
            in
            let _:Prims.unit = lemma_receive_keeps v_N mid self task between accept_requests in
            self
        else
          let mid:t_Kernel v_N =
            Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
          in
          let self:t_Kernel v_N =
            { self with f_waits = impl_1__clear v_N self.f_waits task peer } <: t_Kernel v_N
          in
          let between:t_Waits v_N = self.f_waits in
          let self:t_Kernel v_N =
            {
              self with
              f_waits
              =
              {
                self.f_waits with
                f_receiving
                =
                self.f_waits.f_receiving |. (Hs_sophron_task.Abi.impl_TaskIndex__bit task <: u32)
              }
              <:
              t_Waits v_N
            }
            <:
            t_Kernel v_N
          in
          let self:t_Kernel v_N =
            if accept_requests
            then
              let self:t_Kernel v_N =
                {
                  self with
                  f_waits
                  =
                  {
                    self.f_waits with
                    f_accepting
                    =
                    self.f_waits.f_accepting |.
                    (Hs_sophron_task.Abi.impl_TaskIndex__bit task <: u32)
                  }
                  <:
                  t_Waits v_N
                }
                <:
                t_Kernel v_N
              in
              self
            else self
          in
          let _:Prims.unit = lemma_receive_keeps v_N mid self task between accept_requests in
          self)
  | _ -> self

/// Sets notification bits and ends a receive that waits for them. A stopped task takes no
/// bits.
let impl__post (v_N: usize) (self: t_Kernel v_N) (to: Hs_sophron_task.Abi.t_TaskIndex) (bits: u32)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  let stopped:bool =
    (self.f_waits.f_stopped &. (Hs_sophron_task.Abi.impl_TaskIndex__bit to <: u32) <: u32) <>.
    mk_u32 0
  in
  let receiving:bool =
    (self.f_waits.f_receiving &. (Hs_sophron_task.Abi.impl_TaskIndex__bit to <: u32) <: u32) <>.
    mk_u32 0
  in
  match impl__task v_N self to <: Core_models.Option.t_Option t_TaskState with
  | Core_models.Option.Option_Some state ->
    if stopped
    then self
    else
      let posted:t_TaskState = { state with f_pending = state.f_pending |. bits } <: t_TaskState in
      let mask:u32 = posted.f_recv_mask in
      let ready:Core_models.Option.t_Option u32 = impl_2__ready posted mask in
      let before:t_Kernel v_N =
        Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
      in
      (match receiving, ready <: (bool & Core_models.Option.t_Option u32) with
        | true, Core_models.Option.Option_Some ready ->
          let taken:t_TaskState = impl_2__without_pending posted mask in
          let self:t_Kernel v_N = impl__set_task v_N self to taken in
          let _:Prims.unit = lemma_set_task_keeps v_N before self to taken in
          let self:t_Kernel v_N =
            impl__complete_receive v_N
              self
              to
              (Hs_sophron_task.Abi.SyscallReturn_Notified ready
                <:
                Hs_sophron_task.Abi.t_SyscallReturn)
          in
          self
        | _ ->
          let self:t_Kernel v_N = impl__set_task v_N self to posted in
          let _:Prims.unit = lemma_set_task_keeps v_N before self to posted in
          self)
  | _ -> self

/// Posts the bits of the timer of one task when its deadline has come, and disarms it.
let impl__expire_timer
      (v_N: usize)
      (self: t_Kernel v_N)
      (index: Hs_sophron_task.Abi.t_TaskIndex)
      (time_us: u64)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  match impl__task v_N self index <: Core_models.Option.t_Option t_TaskState with
  | Core_models.Option.Option_Some state ->
    (match state.f_timer <: Core_models.Option.t_Option t_Timer with
      | Core_models.Option.Option_Some timer ->
        if timer.f_deadline_us >. time_us
        then self
        else
          let before:t_Kernel v_N =
            Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
          in
          let next:t_TaskState =
            {
              state with
              f_timer = Core_models.Option.Option_None <: Core_models.Option.t_Option t_Timer
            }
            <:
            t_TaskState
          in
          let self:t_Kernel v_N = impl__set_task v_N self index next in
          let _:Prims.unit = lemma_set_task_keeps v_N before self index next in
          impl__post v_N self index timer.f_bits
      | _ -> self)
  | _ -> self

/// Posts the bits of each timer whose deadline has come, and disarms it (SPH-KRN-021).
let impl__expire_timers (v_N: usize) (self: t_Kernel v_N) (time_us: u64)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  let before:t_Kernel v_N =
    Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
  in
  let self:t_Kernel v_N =
    Rust_primitives.Hax.Folds.fold_range (mk_u8 0)
      self.f_config.Hs_sophron_kernel.Config.f_task_count
      (fun self temp_1_ ->
          let self:t_Kernel v_N = self in
          let _:u8 = temp_1_ in
          keeps v_N before self)
      self
      (fun self index ->
          let self:t_Kernel v_N = self in
          let index:u8 = index in
          let self:t_Kernel v_N =
            impl__expire_timer v_N
              self
              (Hs_sophron_task.Abi.TaskIndex index <: Hs_sophron_task.Abi.t_TaskIndex)
              time_us
          in
          self)
  in
  self

/// Delivers an interrupt and masks it (SPH-KRN-030).
let impl__interrupt (v_N: usize) (self: t_Kernel v_N) (irq: u8)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  match
    Hs_sophron_kernel.Config.impl_2__irq_index v_N self.f_config irq
    <:
    Core_models.Option.t_Option usize
  with
  | Core_models.Option.Option_Some index ->
    (match
        Core_models.Slice.impl__get #Hs_sophron_kernel.Config.t_IrqConfig
          #usize
          (self.f_config.Hs_sophron_kernel.Config.f_irqs
            <:
            t_Slice Hs_sophron_kernel.Config.t_IrqConfig)
          index
        <:
        Core_models.Option.t_Option Hs_sophron_kernel.Config.t_IrqConfig
      with
      | Core_models.Option.Option_Some entry ->
        let (owner: Hs_sophron_task.Abi.t_TaskIndex), (bits: u32) =
          entry.Hs_sophron_kernel.Config.f_owner, entry.Hs_sophron_kernel.Config.f_bits
          <:
          (Hs_sophron_task.Abi.t_TaskIndex & u32)
        in
        let before:t_Kernel v_N =
          Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
        in
        let self:t_Kernel v_N =
          { self with f_masked_irqs = self.f_masked_irqs |. (bit index <: u32) } <: t_Kernel v_N
        in
        let _:Prims.unit = lemma_frame_keeps v_N before self in
        let self:t_Kernel v_N = impl__post v_N self owner bits in
        self
      | _ -> self)
  | _ -> self

/// Faults a task with the policy of its band (SPH-KRN-061, SPH-KRN-062).
let impl__fault_task
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (kind: Hs_sophron_task.Abi.t_FaultKind)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  match
    Hs_sophron_kernel.Config.impl_2__task v_N self.f_config task
    <:
    Core_models.Option.t_Option Hs_sophron_kernel.Config.t_TaskConfig
  with
  | Core_models.Option.Option_Some config ->
    let is_safety:bool =
      config.Hs_sophron_kernel.Config.f_band =.
      (Hs_sophron_table.Layout.Band_Safety <: Hs_sophron_table.Layout.t_Band)
    in
    if is_safety
    then
      let self:t_Kernel v_N =
        impl__halt v_N
          self
          (Hs_sophron_kernel.Event.HaltReason_SafetyFault
            ({ Hs_sophron_kernel.Event.f_task = task; Hs_sophron_kernel.Event.f_kind = kind })
            <:
            Hs_sophron_kernel.Event.t_HaltReason)
      in
      self
    else
      let self:t_Kernel v_N =
        impl__stop_task v_N
          self
          task
          (Core_models.Option.Option_Some kind
            <:
            Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind)
      in
      let supervisor:Hs_sophron_task.Abi.t_TaskIndex =
        self.f_config.Hs_sophron_kernel.Config.f_supervisor
      in
      let fault_bits:u32 = self.f_config.Hs_sophron_kernel.Config.f_fault_bits in
      impl__post v_N self supervisor fault_bits
  | _ -> self

/// Handles a post system call (SPH-KRN-023).
let impl__post_call
      (v_N: usize)
      (self: t_Kernel v_N)
      (task to: Hs_sophron_task.Abi.t_TaskIndex)
      (bits: u32)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  match
    Hs_sophron_kernel.Config.impl_2__task v_N self.f_config task
    <:
    Core_models.Option.t_Option Hs_sophron_kernel.Config.t_TaskConfig
  with
  | Core_models.Option.Option_Some config ->
    let permitted:bool =
      (config.Hs_sophron_kernel.Config.f_post_mask &.
        (Hs_sophron_task.Abi.impl_TaskIndex__bit to <: u32)
        <:
        u32) <>.
      mk_u32 0
    in
    if ~.permitted
    then
      let self:t_Kernel v_N =
        impl__fault_task v_N
          self
          task
          (Hs_sophron_task.Abi.FaultKind_SyscallViolation <: Hs_sophron_task.Abi.t_FaultKind)
      in
      self
    else
      let self:t_Kernel v_N = impl__post v_N self to bits in
      impl__complete v_N
        self
        task
        (Hs_sophron_task.Abi.SyscallReturn_Done <: Hs_sophron_task.Abi.t_SyscallReturn)
  | _ -> self

/// Unmasks an interrupt for its owner (SPH-KRN-031).
let impl__unmask_irq
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (irq: u8)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  match
    Hs_sophron_kernel.Config.impl_2__irq_index v_N self.f_config irq
    <:
    Core_models.Option.t_Option usize
  with
  | Core_models.Option.Option_Some index ->
    (match
        Core_models.Slice.impl__get #Hs_sophron_kernel.Config.t_IrqConfig
          #usize
          (self.f_config.Hs_sophron_kernel.Config.f_irqs
            <:
            t_Slice Hs_sophron_kernel.Config.t_IrqConfig)
          index
        <:
        Core_models.Option.t_Option Hs_sophron_kernel.Config.t_IrqConfig
      with
      | Core_models.Option.Option_Some entry ->
        let is_owner:bool = entry.Hs_sophron_kernel.Config.f_owner =. task in
        if ~.is_owner
        then
          let self:t_Kernel v_N =
            impl__fault_task v_N
              self
              task
              (Hs_sophron_task.Abi.FaultKind_SyscallViolation <: Hs_sophron_task.Abi.t_FaultKind)
          in
          self
        else
          let before:t_Kernel v_N =
            Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
          in
          let self:t_Kernel v_N =
            { self with f_masked_irqs = self.f_masked_irqs &. (~.(bit index <: u32) <: u32) }
            <:
            t_Kernel v_N
          in
          let _:Prims.unit = lemma_frame_keeps v_N before self in
          impl__complete v_N
            self
            task
            (Hs_sophron_task.Abi.SyscallReturn_Done <: Hs_sophron_task.Abi.t_SyscallReturn)
      | _ -> self)
  | _ ->
    let self:t_Kernel v_N =
      impl__fault_task v_N
        self
        task
        (Hs_sophron_task.Abi.FaultKind_SyscallViolation <: Hs_sophron_task.Abi.t_FaultKind)
    in
    self

/// Faults `target` for a task with the fault report (SPH-KRN-080). A stopped target is not
/// faulted again.
let impl__report_fault
      (v_N: usize)
      (self: t_Kernel v_N)
      (task target: Hs_sophron_task.Abi.t_TaskIndex)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  let granted:bool = impl__granted v_N self task Hs_sophron_table.Layout.v_GRANT_FAULT_REPORT in
  let known:bool =
    Core_models.Option.impl__is_some #Hs_sophron_kernel.Config.t_TaskConfig
      (Hs_sophron_kernel.Config.impl_2__task v_N self.f_config target
        <:
        Core_models.Option.t_Option Hs_sophron_kernel.Config.t_TaskConfig)
  in
  let valid:bool = granted && known && target <>. task in
  if ~.valid
  then
    let self:t_Kernel v_N =
      impl__fault_task v_N
        self
        task
        (Hs_sophron_task.Abi.FaultKind_SyscallViolation <: Hs_sophron_task.Abi.t_FaultKind)
    in
    self
  else
    let stopped:bool =
      (self.f_waits.f_stopped &. (Hs_sophron_task.Abi.impl_TaskIndex__bit target <: u32) <: u32) <>.
      mk_u32 0
    in
    let self:t_Kernel v_N =
      if ~.stopped
      then
        let self:t_Kernel v_N =
          impl__fault_task v_N
            self
            target
            (Hs_sophron_task.Abi.FaultKind_Reported <: Hs_sophron_task.Abi.t_FaultKind)
        in
        self
      else self
    in
    if Core_models.Option.impl__is_some #Hs_sophron_kernel.Event.t_HaltReason self.f_halted
    then self
    else
      impl__complete v_N
        self
        task
        (Hs_sophron_task.Abi.SyscallReturn_Done <: Hs_sophron_task.Abi.t_SyscallReturn)

/// Gives a task with the task state query whether `target` is stopped, and its generation
/// (SPH-KRN-081).
let impl__task_state
      (v_N: usize)
      (self: t_Kernel v_N)
      (task target: Hs_sophron_task.Abi.t_TaskIndex)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  let granted:bool = impl__granted v_N self task Hs_sophron_table.Layout.v_GRANT_TASK_STATE in
  let known:bool =
    Core_models.Option.impl__is_some #Hs_sophron_kernel.Config.t_TaskConfig
      (Hs_sophron_kernel.Config.impl_2__task v_N self.f_config target
        <:
        Core_models.Option.t_Option Hs_sophron_kernel.Config.t_TaskConfig)
  in
  match
    granted, known, impl__task_ref v_N self target
    <:
    (bool & bool & Core_models.Option.t_Option t_TaskState)
  with
  | true, true, Core_models.Option.Option_Some state ->
    let status:Hs_sophron_task.Abi.t_TaskStatus =
      {
        Hs_sophron_task.Abi.f_stopped
        =
        (self.f_waits.f_stopped &. (Hs_sophron_task.Abi.impl_TaskIndex__bit target <: u32) <: u32) <>.
        mk_u32 0;
        Hs_sophron_task.Abi.f_generation = state.f_generation
      }
      <:
      Hs_sophron_task.Abi.t_TaskStatus
    in
    impl__complete v_N
      self
      task
      (Hs_sophron_task.Abi.SyscallReturn_TaskState status <: Hs_sophron_task.Abi.t_SyscallReturn)
  | _ ->
    let self:t_Kernel v_N =
      impl__fault_task v_N
        self
        task
        (Hs_sophron_task.Abi.FaultKind_SyscallViolation <: Hs_sophron_task.Abi.t_FaultKind)
    in
    self

/// Completes a self-test call of a task with the grant, so that the shim core runs the next step
/// of the self-test list of the target; faults a task without it (SPH-SHIM-060, SPH-KRN-070).
/// The kernel core holds no step: the time of the step is time of the running caller, so it
/// counts against its budget.
let impl__self_test (v_N: usize) (self: t_Kernel v_N) (task: Hs_sophron_task.Abi.t_TaskIndex)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  if ~.(impl__granted v_N self task Hs_sophron_table.Layout.v_GRANT_SELF_TEST <: bool)
  then
    let self:t_Kernel v_N =
      impl__fault_task v_N
        self
        task
        (Hs_sophron_task.Abi.FaultKind_SyscallViolation <: Hs_sophron_task.Abi.t_FaultKind)
    in
    self
  else
    impl__complete v_N
      self
      task
      (Hs_sophron_task.Abi.SyscallReturn_SelfTestGranted <: Hs_sophron_task.Abi.t_SyscallReturn)

/// Restarts a QM task or an unclaimed task (SPH-KRN-063).
let impl__restart
      (v_N: usize)
      (self: t_Kernel v_N)
      (supervisor target: Hs_sophron_task.Abi.t_TaskIndex)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  let origin:t_Kernel v_N =
    Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
  in
  match
    Hs_sophron_kernel.Config.impl_2__task v_N self.f_config target
    <:
    Core_models.Option.t_Option Hs_sophron_kernel.Config.t_TaskConfig
  with
  | Core_models.Option.Option_Some config ->
    let is_safety:bool =
      config.Hs_sophron_kernel.Config.f_band =.
      (Hs_sophron_table.Layout.Band_Safety <: Hs_sophron_table.Layout.t_Band)
    in
    if is_safety
    then
      let self:t_Kernel v_N =
        impl__fault_task v_N
          self
          supervisor
          (Hs_sophron_task.Abi.FaultKind_SyscallViolation <: Hs_sophron_task.Abi.t_FaultKind)
      in
      self
    else
      let self:t_Kernel v_N =
        impl__stop_task v_N
          self
          target
          (Core_models.Option.Option_None
            <:
            Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind)
      in
      (match impl__task v_N self target <: Core_models.Option.t_Option t_TaskState with
        | Core_models.Option.Option_Some state ->
          let before:t_Kernel v_N =
            Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
          in
          let next:t_TaskState =
            {
              impl_2__BOOT with
              f_generation = Core_models.Num.impl_u16__wrapping_add state.f_generation (mk_u16 1)
            }
            <:
            t_TaskState
          in
          let self:t_Kernel v_N = impl__set_task v_N self target next in
          let _:Prims.unit = lemma_task_set_others v_N before self target next in
          let self:t_Kernel v_N =
            {
              self with
              f_waits
              =
              {
                self.f_waits with
                f_stopped
                =
                self.f_waits.f_stopped &.
                (~.(Hs_sophron_task.Abi.impl_TaskIndex__bit target <: u32) <: u32)
              }
              <:
              t_Waits v_N
            }
            <:
            t_Kernel v_N
          in
          let self:t_Kernel v_N =
            {
              self with
              f_waits
              =
              {
                self.f_waits with
                f_runnable
                =
                self.f_waits.f_runnable |. (Hs_sophron_task.Abi.impl_TaskIndex__bit target <: u32)
              }
              <:
              t_Waits v_N
            }
            <:
            t_Kernel v_N
          in
          let _:Prims.unit = lemma_restart_keeps v_N origin before self target in
          let restarted:t_Kernel v_N =
            Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
          in
          let self:t_Kernel v_N =
            {
              self with
              f_reset = self.f_reset |. (Hs_sophron_task.Abi.impl_TaskIndex__bit target <: u32)
            }
            <:
            t_Kernel v_N
          in
          let _:Prims.unit = lemma_frame_keeps v_N restarted self in
          let self:t_Kernel v_N =
            impl__complete v_N
              self
              supervisor
              (Hs_sophron_task.Abi.SyscallReturn_Done <: Hs_sophron_task.Abi.t_SyscallReturn)
          in
          self
        | _ -> self)
  | _ ->
    let self:t_Kernel v_N =
      impl__fault_task v_N
        self
        supervisor
        (Hs_sophron_task.Abi.FaultKind_SyscallViolation <: Hs_sophron_task.Abi.t_FaultKind)
    in
    self

/// Handles the calls reserved for the supervisor (SPH-KRN-063, SPH-KRN-064).
let impl__supervisor_call
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (call: Hs_sophron_task.Abi.t_Syscall)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  let is_supervisor:bool = task =. self.f_config.Hs_sophron_kernel.Config.f_supervisor in
  if ~.is_supervisor
  then
    let self:t_Kernel v_N =
      impl__fault_task v_N
        self
        task
        (Hs_sophron_task.Abi.FaultKind_SyscallViolation <: Hs_sophron_task.Abi.t_FaultKind)
    in
    self
  else
    match call <: Hs_sophron_task.Abi.t_Syscall with
    | Hs_sophron_task.Abi.Syscall_Restart { Hs_sophron_task.Abi.f_task = target } ->
      let self:t_Kernel v_N = impl__restart v_N self task target in
      self
    | _ ->
      match call <: Hs_sophron_task.Abi.t_Syscall with
      | Hs_sophron_task.Abi.Syscall_Faults { Hs_sophron_task.Abi.f_part = part } ->
        if part >=. Hs_sophron_task.Capacity.v_FAULT_PARTS
        then
          let self:t_Kernel v_N =
            impl__fault_task v_N
              self
              task
              (Hs_sophron_task.Abi.FaultKind_SyscallViolation <: Hs_sophron_task.Abi.t_FaultKind)
          in
          self
        else
          let faults:Hs_sophron_task.Abi.t_FaultPart = impl__fault_part v_N self part in
          let self:t_Kernel v_N =
            impl__complete v_N
              self
              task
              (Hs_sophron_task.Abi.SyscallReturn_Faults faults
                <:
                Hs_sophron_task.Abi.t_SyscallReturn)
          in
          self
      | _ ->
        impl__fault_task v_N
          self
          task
          (Hs_sophron_task.Abi.FaultKind_SyscallViolation <: Hs_sophron_task.Abi.t_FaultKind)

/// Handles the calls that the image table grants to named tasks, and passes each other call to
/// [`Kernel::supervisor_call`] (SPH-KRN-080, SPH-KRN-081, SPH-SHIM-060).
let impl__privileged_call
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (call: Hs_sophron_task.Abi.t_Syscall)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  match call <: Hs_sophron_task.Abi.t_Syscall with
  | Hs_sophron_task.Abi.Syscall_ReportFault { Hs_sophron_task.Abi.f_task = target } ->
    let self:t_Kernel v_N = impl__report_fault v_N self task target in
    self
  | _ ->
    match call <: Hs_sophron_task.Abi.t_Syscall with
    | Hs_sophron_task.Abi.Syscall_TaskState { Hs_sophron_task.Abi.f_task = target } ->
      let self:t_Kernel v_N = impl__task_state v_N self task target in
      self
    | _ ->
      match call <: Hs_sophron_task.Abi.t_Syscall with
      | Hs_sophron_task.Abi.Syscall_SelfTest  ->
        let self:t_Kernel v_N = impl__self_test v_N self task in
        self
      | _ -> impl__supervisor_call v_N self task call

/// Handles the system calls that do not block.
let impl__control_call
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (call: Hs_sophron_task.Abi.t_Syscall)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  let time_us:u64 = self.f_last_time_us in
  match call <: Hs_sophron_task.Abi.t_Syscall with
  | Hs_sophron_task.Abi.Syscall_SetTimer
    { Hs_sophron_task.Abi.f_deadline_us = deadline_us ; Hs_sophron_task.Abi.f_bits = bits } ->
    let self:t_Kernel v_N =
      impl__set_timer v_N
        self
        task
        (Core_models.Option.Option_Some ({ f_deadline_us = deadline_us; f_bits = bits } <: t_Timer)
          <:
          Core_models.Option.t_Option t_Timer)
    in
    self
  | _ ->
    match call <: Hs_sophron_task.Abi.t_Syscall with
    | Hs_sophron_task.Abi.Syscall_ClearTimer  ->
      let self:t_Kernel v_N =
        impl__set_timer v_N
          self
          task
          (Core_models.Option.Option_None <: Core_models.Option.t_Option t_Timer)
      in
      self
    | _ ->
      match call <: Hs_sophron_task.Abi.t_Syscall with
      | Hs_sophron_task.Abi.Syscall_Now  ->
        let self:t_Kernel v_N =
          impl__complete v_N
            self
            task
            (Hs_sophron_task.Abi.SyscallReturn_Now time_us <: Hs_sophron_task.Abi.t_SyscallReturn)
        in
        self
      | _ ->
        match call <: Hs_sophron_task.Abi.t_Syscall with
        | Hs_sophron_task.Abi.Syscall_DeviceId  ->
          let self:t_Kernel v_N =
            impl__complete v_N
              self
              task
              (Hs_sophron_task.Abi.SyscallReturn_DeviceId self.f_device_id
                <:
                Hs_sophron_task.Abi.t_SyscallReturn)
          in
          self
        | _ ->
          match call <: Hs_sophron_task.Abi.t_Syscall with
          | Hs_sophron_task.Abi.Syscall_UnmaskIrq { Hs_sophron_task.Abi.f_irq = irq } ->
            let self:t_Kernel v_N = impl__unmask_irq v_N self task irq in
            self
          | _ ->
            match call <: Hs_sophron_task.Abi.t_Syscall with
            | Hs_sophron_task.Abi.Syscall_Panic  ->
              let self:t_Kernel v_N =
                impl__fault_task v_N
                  self
                  task
                  (Hs_sophron_task.Abi.FaultKind_Panic <: Hs_sophron_task.Abi.t_FaultKind)
              in
              self
            | _ -> impl__privileged_call v_N self task call

/// Handles a send (SPH-KRN-040).
let impl__send
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (request: t_Outgoing)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  match
    Hs_sophron_kernel.Config.impl_2__task v_N self.f_config task
    <:
    Core_models.Option.t_Option Hs_sophron_kernel.Config.t_TaskConfig
  with
  | Core_models.Option.Option_Some config ->
    let to:Hs_sophron_task.Abi.t_TaskIndex = request.f_to in
    let permitted:bool =
      (config.Hs_sophron_kernel.Config.f_send_mask &.
        (Hs_sophron_task.Abi.impl_TaskIndex__bit to <: u32)
        <:
        u32) <>.
      mk_u32 0
    in
    let valid:bool = permitted && fits request.f_len && fits request.f_reply_capacity in
    if ~.valid
    then
      let self:t_Kernel v_N =
        impl__fault_task v_N
          self
          task
          (Hs_sophron_task.Abi.FaultKind_SyscallViolation <: Hs_sophron_task.Abi.t_FaultKind)
      in
      self
    else
      let receiver_stopped:bool =
        (self.f_waits.f_stopped &. (Hs_sophron_task.Abi.impl_TaskIndex__bit to <: u32) <: u32) <>.
        mk_u32 0
      in
      if receiver_stopped
      then
        let self:t_Kernel v_N =
          impl__complete v_N
            self
            task
            (Hs_sophron_task.Abi.SyscallReturn_ReceiverFailed <: Hs_sophron_task.Abi.t_SyscallReturn
            )
        in
        self
      else
        (match impl__task v_N self task <: Core_models.Option.t_Option t_TaskState with
          | Core_models.Option.Option_Some sender ->
            let before:t_Kernel v_N =
              Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
            in
            let next:t_TaskState = { sender with f_outgoing = request } <: t_TaskState in
            let self:t_Kernel v_N = impl__set_task v_N self task next in
            let self:t_Kernel v_N =
              { self with f_waits = impl_1__clear v_N self.f_waits task sender.f_outgoing.f_to }
              <:
              t_Kernel v_N
            in
            let between:t_Waits v_N = self.f_waits in
            let self:t_Kernel v_N =
              {
                self with
                f_waits
                =
                { self.f_waits with f_queued = impl_1__add v_N self.f_waits.f_queued to task }
                <:
                t_Waits v_N
              }
              <:
              t_Kernel v_N
            in
            let _:Prims.unit =
              lemma_inv_parts v_N before;
              Hs_sophron_kernel.Config.lemma_count_ok v_N before.f_config;
              Hs_sophron_kernel.Config.lemma_sends_ok v_N before.f_config task._0 to._0;
              lemma_send_keeps v_N before self task next between;
              lemma_sent_deliverable v_N self task to
            in
            let takes_requests:bool =
              (self.f_waits.f_accepting &. (Hs_sophron_task.Abi.impl_TaskIndex__bit to <: u32)
                <:
                u32) <>.
              mk_u32 0
            in
            if takes_requests
            then
              let self:t_Kernel v_N = impl__deliver_request v_N self task to in
              self
            else self
          | _ -> self)
  | _ -> self

/// Handles a reply (SPH-KRN-041).
let impl__reply
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (to: Hs_sophron_task.Abi.t_TaskId)
      (code len: u16)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  if ~.(fits len <: bool)
  then
    let self:t_Kernel v_N =
      impl__fault_task v_N
        self
        task
        (Hs_sophron_task.Abi.FaultKind_SyscallViolation <: Hs_sophron_task.Abi.t_FaultKind)
    in
    self
  else
    match
      impl__task_ref v_N self to.Hs_sophron_task.Abi.f_index
      <:
      Core_models.Option.t_Option t_TaskState
    with
    | Core_models.Option.Option_Some sender ->
      let waits_for_caller:bool =
        ((impl_1__served_by v_N self.f_waits task <: u32) &.
          (Hs_sophron_task.Abi.impl_TaskIndex__bit to.Hs_sophron_task.Abi.f_index <: u32)
          <:
          u32) <>.
        mk_u32 0
      in
      let same_instance:bool = sender.f_generation =. to.Hs_sophron_task.Abi.f_generation in
      let deliver:bool = waits_for_caller && same_instance in
      if ~.deliver
      then
        let self:t_Kernel v_N =
          impl__complete v_N
            self
            task
            (Hs_sophron_task.Abi.SyscallReturn_ReplyDiscarded <: Hs_sophron_task.Abi.t_SyscallReturn
            )
        in
        self
      else
        let capacity:u16 = sender.f_outgoing.f_reply_capacity in
        let cut:u16 = if len >. capacity then capacity else len in
        let before:t_Kernel v_N =
          Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
        in
        let self:t_Kernel v_N =
          {
            self with
            f_transfer
            =
            Core_models.Option.Option_Some
            ({
                Hs_sophron_kernel.Event.f_from = task;
                Hs_sophron_kernel.Event.f_to = to.Hs_sophron_task.Abi.f_index;
                Hs_sophron_kernel.Event.f_len = cut
              }
              <:
              Hs_sophron_kernel.Event.t_Transfer)
            <:
            Core_models.Option.t_Option Hs_sophron_kernel.Event.t_Transfer
          }
          <:
          t_Kernel v_N
        in
        let _:Prims.unit = lemma_frame_keeps v_N before self in
        let self:t_Kernel v_N =
          impl__complete v_N
            self
            to.Hs_sophron_task.Abi.f_index
            (Hs_sophron_task.Abi.SyscallReturn_Reply
              ({ Hs_sophron_task.Abi.f_code = code; Hs_sophron_task.Abi.f_len = cut })
              <:
              Hs_sophron_task.Abi.t_SyscallReturn)
        in
        impl__complete v_N
          self
          task
          (Hs_sophron_task.Abi.SyscallReturn_Done <: Hs_sophron_task.Abi.t_SyscallReturn)
    | _ ->
      let self:t_Kernel v_N =
        impl__fault_task v_N
          self
          task
          (Hs_sophron_task.Abi.FaultKind_SyscallViolation <: Hs_sophron_task.Abi.t_FaultKind)
      in
      self

/// Handles a system call of the running task.
let impl__syscall
      (v_N: usize)
      (self: t_Kernel v_N)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (call: Hs_sophron_task.Abi.t_Syscall)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  match call <: Hs_sophron_task.Abi.t_Syscall with
  | Hs_sophron_task.Abi.Syscall_Recv
    { Hs_sophron_task.Abi.f_mask = mask ; Hs_sophron_task.Abi.f_accept_requests = accept_requests } ->
    let self:t_Kernel v_N = impl__recv v_N self task mask accept_requests in
    self
  | _ ->
    match call <: Hs_sophron_task.Abi.t_Syscall with
    | Hs_sophron_task.Abi.Syscall_Post
      { Hs_sophron_task.Abi.f_to = to ; Hs_sophron_task.Abi.f_bits = bits } ->
      let self:t_Kernel v_N = impl__post_call v_N self task to bits in
      self
    | _ ->
      match call <: Hs_sophron_task.Abi.t_Syscall with
      | Hs_sophron_task.Abi.Syscall_Send
        { Hs_sophron_task.Abi.f_to = to ;
          Hs_sophron_task.Abi.f_op = op ;
          Hs_sophron_task.Abi.f_len = len ;
          Hs_sophron_task.Abi.f_reply_capacity = reply_capacity } ->
        let request:t_Outgoing =
          { f_to = to; f_op = op; f_len = len; f_reply_capacity = reply_capacity } <: t_Outgoing
        in
        let self:t_Kernel v_N = impl__send v_N self task request in
        self
      | _ ->
        match call <: Hs_sophron_task.Abi.t_Syscall with
        | Hs_sophron_task.Abi.Syscall_Reply
          { Hs_sophron_task.Abi.f_to = to ;
            Hs_sophron_task.Abi.f_code = code ;
            Hs_sophron_task.Abi.f_len = len } ->
          let self:t_Kernel v_N = impl__reply v_N self task to code len in
          self
        | _ -> impl__control_call v_N self task call

/// Faults the running task when it used more than its budget (SPH-KRN-051). Gives true when
/// it did.
let impl__check_budget (v_N: usize) (self: t_Kernel v_N)
    : Prims.Pure (t_Kernel v_N & bool)
      Prims.l_True
      (ensures
        fun temp_0_ ->
          let (self_e_future: t_Kernel v_N), (_: bool) = temp_0_ in
          keeps v_N self self_e_future) =
  match self.f_running <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex with
  | Core_models.Option.Option_Some running ->
    (match impl__task_ref v_N self running <: Core_models.Option.t_Option t_TaskState with
      | Core_models.Option.Option_Some task ->
        (match
            Hs_sophron_kernel.Config.impl_2__task v_N self.f_config running
            <:
            Core_models.Option.t_Option Hs_sophron_kernel.Config.t_TaskConfig
          with
          | Core_models.Option.Option_Some config ->
            let overran:bool = task.f_used_us >. config.Hs_sophron_kernel.Config.f_budget_us in
            let self:t_Kernel v_N =
              if overran
              then
                let self:t_Kernel v_N =
                  impl__fault_task v_N
                    self
                    running
                    (Hs_sophron_task.Abi.FaultKind_BudgetOverrun <: Hs_sophron_task.Abi.t_FaultKind)
                in
                self
              else self
            in
            self, overran <: (t_Kernel v_N & bool)
          | _ -> self, false <: (t_Kernel v_N & bool))
      | _ -> self, false <: (t_Kernel v_N & bool))
  | _ -> self, false <: (t_Kernel v_N & bool)

let impl__dispatch
      (v_N: usize)
      (self: t_Kernel v_N)
      (kind: Hs_sophron_kernel.Event.t_EventKind)
      (overrun: bool)
    : Prims.Pure (t_Kernel v_N)
      Prims.l_True
      (ensures
        fun self_e_future ->
          let self_e_future:t_Kernel v_N = self_e_future in
          keeps v_N self self_e_future) =
  match kind <: Hs_sophron_kernel.Event.t_EventKind with
  | Hs_sophron_kernel.Event.EventKind_Boot { Hs_sophron_kernel.Event.f_device_id = device_id } ->
    let self:t_Kernel v_N = impl__boot v_N self device_id in
    self
  | _ ->
    match kind <: Hs_sophron_kernel.Event.t_EventKind with
    | Hs_sophron_kernel.Event.EventKind_Interrupt { Hs_sophron_kernel.Event.f_irq = irq } ->
      let self:t_Kernel v_N = impl__interrupt v_N self irq in
      self
    | _ ->
      if overrun
      then self
      else
        match kind <: Hs_sophron_kernel.Event.t_EventKind with
        | Hs_sophron_kernel.Event.EventKind_Syscall
          { Hs_sophron_kernel.Event.f_task = task ; Hs_sophron_kernel.Event.f_call = call } ->
          let self:t_Kernel v_N = impl__syscall v_N self task call in
          self
        | _ ->
          match kind <: Hs_sophron_kernel.Event.t_EventKind with
          | Hs_sophron_kernel.Event.EventKind_Fault
            { Hs_sophron_kernel.Event.f_task = task ; Hs_sophron_kernel.Event.f_kind = kind } ->
            let self:t_Kernel v_N = impl__fault_task v_N self task kind in
            self
          | _ -> self

/// Makes one kernel decision (SPH-KRN-001).
let impl__step (v_N: usize) (self: t_Kernel v_N) (event: Hs_sophron_kernel.Event.t_Event)
    : Prims.Pure (t_Kernel v_N & Hs_sophron_kernel.Event.t_Outcome)
      Prims.l_True
      (ensures
        fun temp_0_ ->
          let (self_e_future: t_Kernel v_N), (outcome: Hs_sophron_kernel.Event.t_Outcome) =
            temp_0_
          in
          b2t (obeys_safe_state v_N self self_e_future outcome <: bool) /\
          keeps v_N self self_e_future /\ runs_if v_N self self_e_future outcome) =
  if Core_models.Option.impl__is_some #Hs_sophron_kernel.Event.t_HaltReason self.f_halted
  then
    let _:Prims.unit = lemma_safe_runs v_N self self in
    self, Hs_sophron_kernel.Event.impl_Outcome__SAFE
    <:
    (t_Kernel v_N & Hs_sophron_kernel.Event.t_Outcome)
  else
    let violation:Core_models.Option.t_Option Hs_sophron_kernel.Event.t_ContractViolation =
      impl__find_contract_violation v_N self event
    in
    match violation <: Core_models.Option.t_Option Hs_sophron_kernel.Event.t_ContractViolation with
    | Core_models.Option.Option_Some violation ->
      let before:t_Kernel v_N =
        Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
      in
      let self:t_Kernel v_N =
        impl__halt v_N
          self
          (Hs_sophron_kernel.Event.HaltReason_Contract violation
            <:
            Hs_sophron_kernel.Event.t_HaltReason)
      in
      let _:Prims.unit = lemma_safe_runs v_N before self in
      self, Hs_sophron_kernel.Event.impl_Outcome__SAFE
      <:
      (t_Kernel v_N & Hs_sophron_kernel.Event.t_Outcome)
    | _ ->
      let before:t_Kernel v_N =
        Core_models.Clone.f_clone #(t_Kernel v_N) #FStar.Tactics.Typeclasses.solve self
      in
      let self:t_Kernel v_N = { self with f_reset = mk_u32 0 } <: t_Kernel v_N in
      let self:t_Kernel v_N =
        {
          self with
          f_transfer
          =
          Core_models.Option.Option_None
          <:
          Core_models.Option.t_Option Hs_sophron_kernel.Event.t_Transfer
        }
        <:
        t_Kernel v_N
      in
      let _:Prims.unit = lemma_inv_same v_N before self in
      let self:t_Kernel v_N =
        impl__charge_running v_N self event.Hs_sophron_kernel.Event.f_time_us
      in
      let (tmp0: t_Kernel v_N), (out: bool) = impl__check_budget v_N self in
      let self:t_Kernel v_N = tmp0 in
      let overrun:bool = out in
      let self:t_Kernel v_N =
        impl__dispatch v_N self event.Hs_sophron_kernel.Event.f_kind overrun
      in
      let self:t_Kernel v_N =
        impl__expire_timers v_N self event.Hs_sophron_kernel.Event.f_time_us
      in
      if Core_models.Option.impl__is_some #Hs_sophron_kernel.Event.t_HaltReason self.f_halted
      then
        let _:Prims.unit = lemma_safe_runs v_N before self in
        self, Hs_sophron_kernel.Event.impl_Outcome__SAFE
        <:
        (t_Kernel v_N & Hs_sophron_kernel.Event.t_Outcome)
      else
        let self:t_Kernel v_N =
          impl_1__update_periods v_N self event.Hs_sophron_kernel.Event.f_time_us
        in
        let (tmp0: t_Kernel v_N), (out: Hs_sophron_kernel.Event.t_Outcome) =
          impl__decide v_N self event.Hs_sophron_kernel.Event.f_time_us
        in
        let self:t_Kernel v_N = tmp0 in
        let hax_temp_output:Hs_sophron_kernel.Event.t_Outcome = out in
        self, hax_temp_output <: (t_Kernel v_N & Hs_sophron_kernel.Event.t_Outcome)
