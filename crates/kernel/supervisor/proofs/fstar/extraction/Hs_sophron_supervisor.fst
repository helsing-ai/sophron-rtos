module Hs_sophron_supervisor
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

/// The largest N of a restart policy: the length of the restart history (SPH-SUP-004).
let v_MAX_TIMES: u8 = mk_u8 8

/// The time span of a restart policy.
type t_Window =
  | Window_Unbounded : t_Window
  | Window_Seconds : u32 -> t_Window

/// The restart policy of one task: at most `times` restarts in any `window` (SPH-SUP-003).
type t_RestartPolicy = {
  f_times:u8;
  f_window:t_Window
}

/// N, held to [`MAX_TIMES`] (SPH-SUP-004). The build tool refuses a larger N, so this changes no
/// policy of a valid manifest.
let impl_RestartPolicy__bounded_times (self: t_RestartPolicy) : u8 =
  if self.f_times >. v_MAX_TIMES then v_MAX_TIMES else self.f_times

/// The restart policy of each task, from the manifest.
type t_Policy = {
  f_fault_bits:u32;
  f_task_count:u8;
  f_restarts:t_Array t_RestartPolicy (mk_usize 32)
}

/// The restarts of one task: the time in seconds of each of its last restarts, oldest first, and
/// the number of restarts since the system started.
type t_Restarts = {
  f_times:t_Array u32 (mk_usize 8);
  f_count:u8;
  f_total:u32
}

/// The time of the oldest restart that counts against N, or `None` when fewer than `times`
/// restarts are recorded.
let impl_Restarts__oldest_of (self: t_Restarts) (times: u8) : Core_models.Option.t_Option u32 =
  if self.f_count <. times
  then Core_models.Option.Option_None <: Core_models.Option.t_Option u32
  else
    let skip:usize =
      Core_models.Convert.f_from #usize
        #u8
        #FStar.Tactics.Typeclasses.solve
        (Core_models.Num.impl_u8__saturating_sub self.f_count times <: u8)
    in
    match
      Core_models.Slice.impl__get #u32 #usize (self.f_times <: t_Slice u32) skip
      <:
      Core_models.Option.t_Option u32
    with
    | Core_models.Option.Option_Some oldest ->
      Core_models.Option.Option_Some oldest <: Core_models.Option.t_Option u32
    | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option u32

/// Gives entry `index` of the history after a restart at `now`: the kept entries move down by
/// `skip`, and the new restart follows them.
let impl_Restarts__entry (self: t_Restarts) (index kept: u8) (skip: usize) (now: u32) : u32 =
  if index =. kept
  then now
  else
    if index >. kept
    then mk_u32 0
    else
      let from:usize =
        Core_models.Num.impl_usize__saturating_add (Core_models.Convert.f_from #usize
              #u8
              #FStar.Tactics.Typeclasses.solve
              index
            <:
            usize)
          skip
      in
      match
        Core_models.Slice.impl__get #u32 #usize (self.f_times <: t_Slice u32) from
        <:
        Core_models.Option.t_Option u32
      with
      | Core_models.Option.Option_Some time -> time
      | _ -> mk_u32 0

/// Gives the restarts with one more at `now`. A full history drops its oldest entry. The function
/// returns a new value, so that hax extracts it with no mutable reference (SPH-PROC-015).
let impl_Restarts__with_restart (self: t_Restarts) (now: u32) : t_Restarts =
  let full:bool = self.f_count >=. v_MAX_TIMES in
  let kept:u8 =
    if full then Core_models.Num.impl_u8__saturating_sub v_MAX_TIMES (mk_u8 1) else self.f_count
  in
  let skip:usize =
    Core_models.Convert.f_from #usize
      #u8
      #FStar.Tactics.Typeclasses.solve
      (Core_models.Num.impl_u8__saturating_sub self.f_count kept <: u8)
  in
  let times:t_Array u32 (mk_usize 8) = Rust_primitives.Hax.repeat (mk_u32 0) (mk_usize 8) in
  let times:t_Array u32 (mk_usize 8) =
    Rust_primitives.Hax.Folds.fold_range (mk_u8 0)
      v_MAX_TIMES
      (fun times temp_1_ ->
          let times:t_Array u32 (mk_usize 8) = times in
          let _:u8 = temp_1_ in
          true)
      times
      (fun times index ->
          let times:t_Array u32 (mk_usize 8) = times in
          let index:u8 = index in
          let value:u32 = impl_Restarts__entry self index kept skip now in
          let times:t_Array u32 (mk_usize 8) =
            Rust_primitives.Hax.Monomorphized_update_at.update_at_usize times
              (Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve index <: usize
              )
              value
          in
          times)
  in
  {
    f_times = times;
    f_count = Core_models.Num.impl_u8__saturating_add kept (mk_u8 1);
    f_total = Core_models.Num.impl_u32__saturating_add self.f_total (mk_u32 1)
  }
  <:
  t_Restarts

/// The restart history of each task and the current time.
type t_History = {
  f_restarts:t_Array t_Restarts (mk_usize 32);
  f_now:u32
}

/// What the policy permits for one faulted task at one time.
type t_Verdict =
  | Verdict_Restart : t_Verdict
  | Verdict_Defer : u32 -> t_Verdict
  | Verdict_Abandon : t_Verdict

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_38': Core_models.Cmp.t_PartialEq t_Verdict t_Verdict

unfold
let impl_38 = impl_38'

/// Gives the verdict for a faulted task with `policy` and `restarts` at `now` (SPH-SUP-003).
let verdict (policy: t_RestartPolicy) (restarts: t_Restarts) (now: u32) : t_Verdict =
  let times:u8 = impl_RestartPolicy__bounded_times policy in
  if times =. mk_u8 0
  then Verdict_Abandon <: t_Verdict
  else
    match impl_Restarts__oldest_of restarts times <: Core_models.Option.t_Option u32 with
    | Core_models.Option.Option_Some oldest ->
      (match policy.f_window <: t_Window with
        | Window_Seconds seconds ->
          let latest:u32 =
            Core_models.Num.impl_u32__saturating_sub (Core_models.Num.impl_u32__saturating_sub Core_models.Num.impl_u32__MAX
                  seconds
                <:
                u32)
              (mk_u32 1)
          in
          if oldest >. latest
          then Verdict_Abandon <: t_Verdict
          else
            let due:u32 =
              Core_models.Num.impl_u32__saturating_add (Core_models.Num.impl_u32__saturating_add oldest
                    seconds
                  <:
                  u32)
                (mk_u32 1)
            in
            if now >=. due then Verdict_Restart <: t_Verdict else Verdict_Defer due <: t_Verdict
        | _ -> Verdict_Abandon <: t_Verdict)
    | _ -> Verdict_Restart <: t_Verdict

/// The decision for one fault record at one time.
type t_Decision = {
  f_restart:u32;
  f_defer:u32;
  f_abandon:u32;
  f_next:Core_models.Option.t_Option u32;
  f_history:t_History
}

/// The current time of a decision at `now`: the later of `now` and the time of the history
/// (SPH-SUP-005).
let current (history: t_History) (now: u32) : u32 =
  if now >. history.f_now then now else history.f_now

/// Tells whether the decision obeys the restart rule for task `index` (SPH-PROC-015): the task
/// restarts only when it faulted, is inside the task count, and fewer than N of its restarts fall in
/// the last T seconds. The F* proof of [`decide`] states this for each task.
let obeys_restart_rule
      (record: Hs_sophron_task.Abi.t_FaultRecord)
      (history: t_History)
      (policy: t_Policy)
      (now: u32)
      (decision: t_Decision)
      (index done: usize)
    : bool =
  if index >=. Hs_sophron_task.Capacity.v_MAX_TASKS
  then true
  else
    let restarted:bool =
      (decision.f_history.f_restarts.[ index ] <: t_Restarts).f_total <>.
      (history.f_restarts.[ index ] <: t_Restarts).f_total
    in
    if ~.restarted
    then true
    else
      let permitted:bool =
        (verdict (policy.f_restarts.[ index ] <: t_RestartPolicy)
            (history.f_restarts.[ index ] <: t_Restarts)
            (current history now <: u32)
          <:
          t_Verdict) =.
        (Verdict_Restart <: t_Verdict)
      in
      Core_models.Option.impl__is_some #Hs_sophron_task.Abi.t_FaultKind
        (record.Hs_sophron_task.Abi.f_faults.[ index ]
          <:
          Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind) &&
      index <. done &&
      permitted

/// The number of task records that the policy covers: the task count, at most [`MAX_TASKS`].
let covered (policy: t_Policy) : u8 =
  let limit:u8 =
    Core_models.Result.impl__unwrap_or #u8
      #Core_models.Num.Error.t_TryFromIntError
      (Core_models.Convert.f_try_from #u8
          #usize
          #FStar.Tactics.Typeclasses.solve
          Hs_sophron_task.Capacity.v_MAX_TASKS
        <:
        Core_models.Result.t_Result u8 Core_models.Num.Error.t_TryFromIntError)
      Core_models.Num.impl_u8__MAX
  in
  if policy.f_task_count >. limit then limit else policy.f_task_count

/// The earlier of `next` and `due`.
let earliest (next: Core_models.Option.t_Option u32) (due: u32) : Core_models.Option.t_Option u32 =
  match next <: Core_models.Option.t_Option u32 with
  | Core_models.Option.Option_Some current ->
    if due <. current
    then Core_models.Option.Option_Some due <: Core_models.Option.t_Option u32
    else Core_models.Option.Option_Some current <: Core_models.Option.t_Option u32
  | _ -> Core_models.Option.Option_Some due <: Core_models.Option.t_Option u32

#push-options "--z3rlimit 200 --split_queries always"

/// Decides which faulted tasks to restart at `now`, in seconds (SPH-SUP-001, SPH-SUP-002,
/// SPH-SUP-003). A `now` earlier than the time of the history does not change the current time
/// (SPH-SUP-005).
/// The loop runs over an index, so that hax extracts it and F* proves the restart rule for every
/// task count, every policy and every time (SPH-PROC-015).
let decide
      (record: Hs_sophron_task.Abi.t_FaultRecord)
      (history: t_History)
      (policy: t_Policy)
      (now: u32)
    : Prims.Pure t_Decision
      Prims.l_True
      (ensures
        fun result ->
          let result:t_Decision = result in
          forall (index: usize).
            b2t (index <. Hs_sophron_task.Capacity.v_MAX_TASKS <: bool) ==>
            b2t
            (obeys_restart_rule record
                history
                policy
                now
                result
                index
                (Core_models.Convert.f_from #usize
                    #u8
                    #FStar.Tactics.Typeclasses.solve
                    (covered policy <: u8)
                  <:
                  usize)
              <:
              bool)) =
  let time:u32 = current history now in
  let decision:t_Decision =
    {
      f_restart = mk_u32 0;
      f_defer = mk_u32 0;
      f_abandon = mk_u32 0;
      f_next = Core_models.Option.Option_None <: Core_models.Option.t_Option u32;
      f_history = history
    }
    <:
    t_Decision
  in
  let decision:t_Decision =
    { decision with f_history = { decision.f_history with f_now = time } <: t_History }
    <:
    t_Decision
  in
  Rust_primitives.Hax.Folds.fold_range (mk_u8 0)
    (covered policy <: u8)
    (fun decision index ->
        let decision:t_Decision = decision in
        let index:u8 = index in
        forall (task: usize).
          b2t (task <. Hs_sophron_task.Capacity.v_MAX_TASKS <: bool) ==>
          b2t
          (obeys_restart_rule record
              history
              policy
              now
              decision
              task
              (Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve index <: usize
              )
            <:
            bool))
    decision
    (fun decision index ->
        let decision:t_Decision = decision in
        let index:u8 = index in
        let task:Hs_sophron_task.Abi.t_TaskIndex =
          Hs_sophron_task.Abi.TaskIndex index <: Hs_sophron_task.Abi.t_TaskIndex
        in
        let slot:usize = Hs_sophron_task.Abi.impl_TaskIndex__as_usize task in
        match
          Core_models.Slice.impl__get #(Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind)
            #usize
            (record.Hs_sophron_task.Abi.f_faults
              <:
              t_Slice (Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind))
            slot
          <:
          Core_models.Option.t_Option (Core_models.Option.t_Option Hs_sophron_task.Abi.t_FaultKind)
        with
        | Core_models.Option.Option_Some (Core_models.Option.Option_Some e_fault) ->
          (match
              Core_models.Slice.impl__get #t_RestartPolicy
                #usize
                (policy.f_restarts <: t_Slice t_RestartPolicy)
                slot,
              Core_models.Slice.impl__get #t_Restarts
                #usize
                (history.f_restarts <: t_Slice t_Restarts)
                slot
              <:
              (Core_models.Option.t_Option t_RestartPolicy & Core_models.Option.t_Option t_Restarts)
            with
            | Core_models.Option.Option_Some restart_policy, Core_models.Option.Option_Some before ->
              let verdict:t_Verdict = verdict restart_policy before time in
              (match verdict <: t_Verdict with
                | Verdict_Restart  ->
                  let next:t_Restarts = impl_Restarts__with_restart before time in
                  let decision:t_Decision =
                    {
                      decision with
                      f_history
                      =
                      {
                        decision.f_history with
                        f_restarts
                        =
                        Rust_primitives.Hax.Monomorphized_update_at.update_at_usize decision
                            .f_history
                            .f_restarts
                          slot
                          next
                      }
                      <:
                      t_History
                    }
                    <:
                    t_Decision
                  in
                  let _:Prims.unit = () in
                  let decision:t_Decision =
                    {
                      decision with
                      f_restart
                      =
                      decision.f_restart |. (Hs_sophron_task.Abi.impl_TaskIndex__bit task <: u32)
                    }
                    <:
                    t_Decision
                  in
                  decision
                | _ ->
                  match verdict <: t_Verdict with
                  | Verdict_Defer due ->
                    let decision:t_Decision =
                      {
                        decision with
                        f_defer
                        =
                        decision.f_defer |. (Hs_sophron_task.Abi.impl_TaskIndex__bit task <: u32)
                      }
                      <:
                      t_Decision
                    in
                    let decision:t_Decision =
                      { decision with f_next = earliest decision.f_next due } <: t_Decision
                    in
                    decision
                  | _ ->
                    {
                      decision with
                      f_abandon
                      =
                      decision.f_abandon |. (Hs_sophron_task.Abi.impl_TaskIndex__bit task <: u32)
                    }
                    <:
                    t_Decision)
            | _ -> decision)
        | _ -> decision)

#pop-options
