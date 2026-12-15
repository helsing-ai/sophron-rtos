module Hs_sophron_watchdog
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

/// The watch window of one task, from its previous check-in (SPH-SUP-020).
type t_WatchWindow = {
  f_min_us:u64;
  f_max_us:u64
}

/// What the watchdog task watches: the window of each task, and which tasks are safety tasks.
type t_Watch = {
  f_windows:t_Array (Core_models.Option.t_Option t_WatchWindow) (mk_usize 32);
  f_safety:u32;
  f_supervisor:Hs_sophron_task.Abi.t_TaskIndex;
  f_check_in_bit:u32
}

let impl_Watch__window (self: t_Watch) (task: Hs_sophron_task.Abi.t_TaskIndex)
    : Core_models.Option.t_Option t_WatchWindow =
  match
    Core_models.Slice.impl__get #(Core_models.Option.t_Option t_WatchWindow)
      #usize
      (self.f_windows <: t_Slice (Core_models.Option.t_Option t_WatchWindow))
      (Hs_sophron_task.Abi.impl_TaskIndex__as_usize task <: usize)
    <:
    Core_models.Option.t_Option (Core_models.Option.t_Option t_WatchWindow)
  with
  | Core_models.Option.Option_Some window -> window
  | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option t_WatchWindow

let impl_Watch__is_safety (self: t_Watch) (task: Hs_sophron_task.Abi.t_TaskIndex) : bool =
  (self.f_safety &. (Hs_sophron_task.Abi.impl_TaskIndex__bit task <: u32) <: u32) <>. mk_u32 0

/// The start of the current window of one task.
type t_Anchor = {
  f_generation:u16;
  f_since_us:Core_models.Option.t_Option u64
}

let impl_Anchor__NONE: t_Anchor =
  {
    f_generation = mk_u16 0;
    f_since_us = Core_models.Option.Option_None <: Core_models.Option.t_Option u64
  }
  <:
  t_Anchor

/// The state of the watchdog task.
type t_Watching = {
  f_anchors:t_Array t_Anchor (mk_usize 32);
  f_failed:bool
}

let impl_Watching__anchor (self: t_Watching) (task: Hs_sophron_task.Abi.t_TaskIndex) : t_Anchor =
  match
    Core_models.Slice.impl__get #t_Anchor
      #usize
      (self.f_anchors <: t_Slice t_Anchor)
      (Hs_sophron_task.Abi.impl_TaskIndex__as_usize task <: usize)
    <:
    Core_models.Option.t_Option t_Anchor
  with
  | Core_models.Option.Option_Some anchor -> anchor
  | _ -> impl_Anchor__NONE

/// The verdict on one check-in.
type t_Verdict =
  | Verdict_Accepted : t_Verdict
  | Verdict_Early : t_Verdict
  | Verdict_Unwatched : t_Verdict

let t_Verdict_cast_to_repr (x: t_Verdict) : isize =
  match x <: t_Verdict with
  | Verdict_Accepted  -> mk_isize 0
  | Verdict_Early  -> mk_isize 1
  | Verdict_Unwatched  -> mk_isize 2

/// The result of one check of the windows.
type t_Tick = {
  f_late:u32;
  f_next_us:Core_models.Option.t_Option u64;
  f_state:t_Watching
}

/// Tells whether an optional time is present (SPH-PROC-052). A match, because the F\* library of
/// the hax pin states `is_some` only in one direction.
let has_time (time: Core_models.Option.t_Option u64) : bool =
  match time <: Core_models.Option.t_Option u64 with
  | Core_models.Option.Option_Some _ -> true
  | _ -> false

/// Gives an optional time, or 0 when it is absent (SPH-PROC-052).
let time_or_zero (time: Core_models.Option.t_Option u64) : u64 =
  match time <: Core_models.Option.t_Option u64 with
  | Core_models.Option.Option_Some time -> time
  | _ -> mk_u64 0

/// Tells whether a task has a window (SPH-PROC-052), for the same reason as [`has_time`].
let is_watched (window: Core_models.Option.t_Option t_WatchWindow) : bool =
  match window <: Core_models.Option.t_Option t_WatchWindow with
  | Core_models.Option.Option_Some _ -> true
  | _ -> false

/// Tells whether a verdict is early (SPH-PROC-052). A match, because F\* reads no derived
/// equality.
let is_early (verdict: t_Verdict) : bool =
  match verdict <: t_Verdict with
  | Verdict_Early  -> true
  | _ -> false

/// Tells whether a check-in obeys the window rules (SPH-PROC-052): it is early exactly when the
/// task has a window, the anchor holds the same generation and a time, and the time is before the
/// window opens. `failed` stays true, and becomes true only for an early check-in of a safety task.
/// An early check-in leaves the task with no window.
let check_in_obeys
      (watch: t_Watch)
      (state: t_Watching)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (generation: u16)
      (now_us: u64)
      (next: t_Watching)
      (verdict: t_Verdict)
    : bool =
  let anchor:t_Anchor = impl_Watching__anchor state task in
  let early:bool = false in
  let early:bool =
    match
      impl_Watch__window watch task, anchor.f_since_us
      <:
      (Core_models.Option.t_Option t_WatchWindow & Core_models.Option.t_Option u64)
    with
    | Core_models.Option.Option_Some window, Core_models.Option.Option_Some since ->
      let early:bool =
        anchor.f_generation =. generation &&
        now_us <. (Core_models.Num.impl_u64__saturating_add since window.f_min_us <: u64)
      in
      early
    | _ -> early
  in
  let failed:bool =
    next.f_failed =. (state.f_failed || early && (impl_Watch__is_safety watch task <: bool))
  in
  let paused:bool =
    ~.early || ~.(has_time (impl_Watching__anchor next task <: t_Anchor).f_since_us <: bool)
  in
  (is_early verdict <: bool) =. early && failed && paused

/// Tells whether `result` is the earlier of `first` and `second` (SPH-PROC-052).
let is_earliest
      (first: Core_models.Option.t_Option u64)
      (second: u64)
      (result: Core_models.Option.t_Option u64)
    : bool =
  match result <: Core_models.Option.t_Option u64 with
  | Core_models.Option.Option_Some result ->
    (match first <: Core_models.Option.t_Option u64 with
      | Core_models.Option.Option_Some first ->
        result <=. first && result <=. second && (result =. first || result =. second)
      | _ -> result =. second)
  | _ -> false

/// Gives the earlier of two optional times.
let earliest (first: Core_models.Option.t_Option u64) (second: u64)
    : Prims.Pure (Core_models.Option.t_Option u64)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option u64 = result in
          is_earliest first second result) =
  match first <: Core_models.Option.t_Option u64 with
  | Core_models.Option.Option_Some first ->
    if second <. first
    then Core_models.Option.Option_Some second <: Core_models.Option.t_Option u64
    else Core_models.Option.Option_Some first <: Core_models.Option.t_Option u64
  | _ -> Core_models.Option.Option_Some second <: Core_models.Option.t_Option u64

/// Tells whether bit `index` of a task mask is set (SPH-PROC-052). The lemmas after it give F\*
/// the bit rules of `|` and `<<` that the proof of [`tick`] needs; F\* proves each of them.
let has_bit (mask: u32) (index: u8) : bool =
  (mask &.
    (Hs_sophron_task.Abi.impl_TaskIndex__bit (Hs_sophron_task.Abi.TaskIndex index
          <:
          Hs_sophron_task.Abi.t_TaskIndex)
      <:
      u32)
    <:
    u32) <>.
  mk_u32 0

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

/// Gives the late mask `late` with the bit of `task` set. The function states the bit rule as its
/// contract, so that F\\* applies it in the proof of [`tick`] (SPH-PROC-052).
let with_late (late: u32) (task: Hs_sophron_task.Abi.t_TaskIndex)
    : Prims.Pure u32
      (requires
        (Core_models.Convert.f_from #usize
            #u8
            #FStar.Tactics.Typeclasses.solve
            task.Hs_sophron_task.Abi._0
          <:
          usize) <.
        Hs_sophron_task.Capacity.v_MAX_TASKS)
      (ensures
        fun result ->
          let result:u32 = result in
          forall (index: u8).
            b2t
            ((Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve index <: usize) <.
              Hs_sophron_task.Capacity.v_MAX_TASKS
              <:
              bool) ==>
            b2t
            ((has_bit result index <: bool) =.
              ((has_bit late index <: bool) || (index =. task.Hs_sophron_task.Abi._0 <: bool))
              <:
              bool)) = late |. (Hs_sophron_task.Abi.impl_TaskIndex__bit task <: u32)

/// Tells whether two optional times are equal (SPH-PROC-052), field by field, because F\* reads no
/// derived equality.
let same_time (first second: Core_models.Option.t_Option u64) : bool =
  match first, second <: (Core_models.Option.t_Option u64 & Core_models.Option.t_Option u64) with
  | Core_models.Option.Option_Some first, Core_models.Option.Option_Some second -> first =. second
  | _ -> ~.(has_time first <: bool) && ~.(has_time second <: bool)

/// Tells whether two anchors are equal, field by field (SPH-PROC-052).
let same_anchor (first second: t_Anchor) : bool =
  first.f_generation =. second.f_generation && same_time first.f_since_us second.f_since_us

/// Tells whether the anchor of task `index` after `set_anchor` is `anchor` for the task that it
/// sets, and the anchor before it for each other task (SPH-PROC-052).
let anchor_after
      (before after: t_Watching)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (anchor: t_Anchor)
      (index: u8)
    : bool =
  let expected:t_Anchor =
    if
      index =. task.Hs_sophron_task.Abi._0 &&
      (Core_models.Convert.f_from #usize
          #u8
          #FStar.Tactics.Typeclasses.solve
          task.Hs_sophron_task.Abi._0
        <:
        usize) <.
      Hs_sophron_task.Capacity.v_MAX_TASKS
    then anchor
    else
      impl_Watching__anchor before
        (Hs_sophron_task.Abi.TaskIndex index <: Hs_sophron_task.Abi.t_TaskIndex)
  in
  same_anchor (impl_Watching__anchor after
        (Hs_sophron_task.Abi.TaskIndex index <: Hs_sophron_task.Abi.t_TaskIndex)
      <:
      t_Anchor)
    expected

/// Gives `state` with `anchor` for `task`. The function is outside the impl block of [`Watching`],
/// because hax reads no contract of a method there. The anchors are updated by value, with no
/// mutable reference, because hax does not extract a mutation through `get_mut` (HAX0003,
/// SPH-PROC-052).
let set_anchor (state: t_Watching) (task: Hs_sophron_task.Abi.t_TaskIndex) (anchor: t_Anchor)
    : Prims.Pure t_Watching
      Prims.l_True
      (ensures
        fun result ->
          let result:t_Watching = result in
          b2t (result.f_failed =. state.f_failed <: bool) /\
          b2t
          (((Core_models.Convert.f_from #usize
                  #u8
                  #FStar.Tactics.Typeclasses.solve
                  task.Hs_sophron_task.Abi._0
                <:
                usize) >=.
              Hs_sophron_task.Capacity.v_MAX_TASKS
              <:
              bool) ||
            (same_anchor (impl_Watching__anchor result task <: t_Anchor) anchor <: bool)) /\
          (forall (index: u8). b2t (anchor_after state result task anchor index <: bool))) =
  let anchors:t_Array t_Anchor (mk_usize 32) = state.f_anchors in
  let index:usize = Hs_sophron_task.Abi.impl_TaskIndex__as_usize task in
  let anchors:t_Array t_Anchor (mk_usize 32) =
    if index <. Hs_sophron_task.Capacity.v_MAX_TASKS
    then
      let anchors:t_Array t_Anchor (mk_usize 32) =
        Rust_primitives.Hax.Monomorphized_update_at.update_at_usize anchors index anchor
      in
      anchors
    else anchors
  in
  { f_anchors = anchors; f_failed = state.f_failed } <: t_Watching

/// Applies one check-in of `task` in generation `generation` at `now_us` (SPH-SUP-020,
/// SPH-SUP-022). A check-in of a new generation starts the first window of the restarted task.
let check_in
      (watch: t_Watch)
      (state: t_Watching)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (generation: u16)
      (now_us: u64)
    : Prims.Pure (t_Watching & t_Verdict)
      Prims.l_True
      (ensures
        fun temp_0_ ->
          let (next: t_Watching), (verdict: t_Verdict) = temp_0_ in
          check_in_obeys watch state task generation now_us next verdict) =
  match impl_Watch__window watch task <: Core_models.Option.t_Option t_WatchWindow with
  | Core_models.Option.Option_Some window ->
    let anchor:t_Anchor = impl_Watching__anchor state task in
    let started:t_Anchor =
      {
        f_generation = generation;
        f_since_us = Core_models.Option.Option_Some now_us <: Core_models.Option.t_Option u64
      }
      <:
      t_Anchor
    in
    let restarted:bool = anchor.f_generation <>. generation in
    (match restarted, anchor.f_since_us <: (bool & Core_models.Option.t_Option u64) with
      | false, Core_models.Option.Option_Some since ->
        let opens:u64 = Core_models.Num.impl_u64__saturating_add since window.f_min_us in
        if now_us <. opens
        then
          let next:t_Watching = set_anchor state task impl_Anchor__NONE in
          let next:t_Watching =
            { next with f_failed = state.f_failed || impl_Watch__is_safety watch task }
            <:
            t_Watching
          in
          next, (Verdict_Early <: t_Verdict) <: (t_Watching & t_Verdict)
        else
          set_anchor state task started, (Verdict_Accepted <: t_Verdict) <: (t_Watching & t_Verdict)
      | _ ->
        set_anchor state task started, (Verdict_Accepted <: t_Verdict) <: (t_Watching & t_Verdict))
  | _ -> state, (Verdict_Unwatched <: t_Verdict) <: (t_Watching & t_Verdict)

/// Gives the time at which the window of a task with `window`, `anchor` and `status` closes after a
/// check at `now_us`, or `None` when the task has no open window after the check: it is unwatched,
/// stopped or late (SPH-PROC-052).
let closes_at
      (window: Core_models.Option.t_Option t_WatchWindow)
      (anchor: t_Anchor)
      (status: Hs_sophron_task.Abi.t_TaskStatus)
      (now_us: u64)
    : Core_models.Option.t_Option u64 =
  match window <: Core_models.Option.t_Option t_WatchWindow with
  | Core_models.Option.Option_Some window ->
    if status.Hs_sophron_task.Abi.f_stopped
    then Core_models.Option.Option_None <: Core_models.Option.t_Option u64
    else
      (match
          anchor.f_generation =. status.Hs_sophron_task.Abi.f_generation, anchor.f_since_us
          <:
          (bool & Core_models.Option.t_Option u64)
        with
        | true, Core_models.Option.Option_Some since ->
          let closes:u64 = Core_models.Num.impl_u64__saturating_add since window.f_max_us in
          if now_us >=. closes
          then Core_models.Option.Option_None <: Core_models.Option.t_Option u64
          else Core_models.Option.Option_Some closes <: Core_models.Option.t_Option u64
        | _ ->
          Core_models.Option.Option_Some
          (Core_models.Num.impl_u64__saturating_add now_us window.f_max_us)
          <:
          Core_models.Option.t_Option u64)
  | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option u64

/// Tells whether the window of a task with `window`, `anchor` and `status` closed at `now_us`: the
/// task is watched, runs in the generation of its anchor, has an anchor, and `now_us` is at or
/// after the close (SPH-PROC-052).
let closed
      (window: Core_models.Option.t_Option t_WatchWindow)
      (anchor: t_Anchor)
      (status: Hs_sophron_task.Abi.t_TaskStatus)
      (now_us: u64)
    : bool =
  match
    window, anchor.f_since_us
    <:
    (Core_models.Option.t_Option t_WatchWindow & Core_models.Option.t_Option u64)
  with
  | Core_models.Option.Option_Some window, Core_models.Option.Option_Some since ->
    ~.status.Hs_sophron_task.Abi.f_stopped &&
    anchor.f_generation =. status.Hs_sophron_task.Abi.f_generation &&
    now_us >=. (Core_models.Num.impl_u64__saturating_add since window.f_max_us <: u64)
  | _ -> false

/// Tells whether a check of one task obeys the window rules (SPH-PROC-052): the late bit of the
/// task is set exactly when it was set or the window closed, a stopped watched task has no window
/// after the check, `next_us` is the earlier of `next_us` before the check and the close time of
/// the task, and `failed` stays true and becomes true only when a safety task is late.
let tick_task_obeys
      (watch: t_Watch)
      (before: t_Tick)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (status: Hs_sophron_task.Abi.t_TaskStatus)
      (now_us: u64)
      (after: t_Tick)
    : bool =
  let window:Core_models.Option.t_Option t_WatchWindow = impl_Watch__window watch task in
  let anchor:t_Anchor = impl_Watching__anchor before.f_state task in
  let late:bool = closed window anchor status now_us in
  let late_bit:bool =
    (has_bit after.f_late task.Hs_sophron_task.Abi._0 <: bool) =.
    ((has_bit before.f_late task.Hs_sophron_task.Abi._0 <: bool) || late)
  in
  let paused:bool =
    ~.(status.Hs_sophron_task.Abi.f_stopped && (is_watched window <: bool)) ||
    ~.(has_time (impl_Watching__anchor after.f_state task <: t_Anchor).f_since_us <: bool)
  in
  let failed:bool =
    after.f_state.f_failed =.
    (before.f_state.f_failed || late && (impl_Watch__is_safety watch task <: bool))
  in
  match closes_at window anchor status now_us <: Core_models.Option.t_Option u64 with
  | Core_models.Option.Option_Some closes ->
    late_bit && paused && failed && is_earliest before.f_next_us closes after.f_next_us
  | _ -> late_bit && paused && failed && same_time after.f_next_us before.f_next_us

#push-options "--z3rlimit 100 --split_queries always"

/// Checks the window of one task; an unwatched task has none.
let tick_task
      (watch: t_Watch)
      (result: t_Tick)
      (task: Hs_sophron_task.Abi.t_TaskIndex)
      (status: Hs_sophron_task.Abi.t_TaskStatus)
      (now_us: u64)
    : Prims.Pure t_Tick
      (requires
        (Core_models.Convert.f_from #usize
            #u8
            #FStar.Tactics.Typeclasses.solve
            task.Hs_sophron_task.Abi._0
          <:
          usize) <.
        Hs_sophron_task.Capacity.v_MAX_TASKS)
      (ensures
        fun next ->
          let next:t_Tick = next in
          b2t (tick_task_obeys watch result task status now_us next <: bool) /\
          (forall (index: u8).
              b2t
              ((index <>. task.Hs_sophron_task.Abi._0 <: bool) &&
                ((Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve index
                    <:
                    usize) <.
                  Hs_sophron_task.Capacity.v_MAX_TASKS
                  <:
                  bool)) ==>
              b2t
              (((has_bit next.f_late index <: bool) =. (has_bit result.f_late index <: bool) <: bool
                ) &&
                (same_anchor (impl_Watching__anchor next.f_state
                        (Hs_sophron_task.Abi.TaskIndex index <: Hs_sophron_task.Abi.t_TaskIndex)
                      <:
                      t_Anchor)
                    (impl_Watching__anchor result.f_state
                        (Hs_sophron_task.Abi.TaskIndex index <: Hs_sophron_task.Abi.t_TaskIndex)
                      <:
                      t_Anchor)
                  <:
                  bool)))) =
  let next:t_Tick = result in
  match impl_Watch__window watch task <: Core_models.Option.t_Option t_WatchWindow with
  | Core_models.Option.Option_Some window ->
    let anchor:t_Anchor = impl_Watching__anchor result.f_state task in
    if status.Hs_sophron_task.Abi.f_stopped
    then
      let paused:t_Anchor =
        {
          f_generation = anchor.f_generation;
          f_since_us = Core_models.Option.Option_None <: Core_models.Option.t_Option u64
        }
        <:
        t_Anchor
      in
      let next:t_Tick = { next with f_state = set_anchor result.f_state task paused } <: t_Tick in
      next
    else
      let started:t_Anchor =
        {
          f_generation = status.Hs_sophron_task.Abi.f_generation;
          f_since_us = Core_models.Option.Option_Some now_us <: Core_models.Option.t_Option u64
        }
        <:
        t_Anchor
      in
      let restarted:bool = anchor.f_generation <>. status.Hs_sophron_task.Abi.f_generation in
      (match restarted, anchor.f_since_us <: (bool & Core_models.Option.t_Option u64) with
        | false, Core_models.Option.Option_Some since ->
          let closes:u64 = Core_models.Num.impl_u64__saturating_add since window.f_max_us in
          if now_us >=. closes
          then
            let next:t_Tick = { next with f_late = with_late result.f_late task } <: t_Tick in
            let next:t_Tick =
              { next with f_state = set_anchor result.f_state task impl_Anchor__NONE } <: t_Tick
            in
            let next:t_Tick =
              {
                next with
                f_state
                =
                {
                  next.f_state with
                  f_failed = result.f_state.f_failed || impl_Watch__is_safety watch task
                }
                <:
                t_Watching
              }
              <:
              t_Tick
            in
            next
          else { next with f_next_us = earliest next.f_next_us closes } <: t_Tick
        | _ ->
          let next:t_Tick =
            { next with f_state = set_anchor result.f_state task started } <: t_Tick
          in
          let next:t_Tick =
            {
              next with
              f_next_us
              =
              earliest next.f_next_us
                (Core_models.Num.impl_u64__saturating_add now_us window.f_max_us <: u64)
            }
            <:
            t_Tick
          in
          next)
  | _ -> next

#pop-options

/// Tells whether a check of task `index` obeys the window rules (SPH-PROC-052), with its state
/// `before` the check, and the result `after` it:
/// - the late bit is set exactly when the window of the task closed;
/// - a stopped watched task has no window after the check;
/// - an open window after the check closes no earlier than `next_us`.
let checked_task_obeys
      (watch: t_Watch)
      (before: t_Watching)
      (status: Hs_sophron_task.Abi.t_TaskStatus)
      (now_us: u64)
      (after: t_Tick)
      (index: u8)
    : bool =
  let task:Hs_sophron_task.Abi.t_TaskIndex =
    Hs_sophron_task.Abi.TaskIndex index <: Hs_sophron_task.Abi.t_TaskIndex
  in
  let window:Core_models.Option.t_Option t_WatchWindow = impl_Watch__window watch task in
  let anchor:t_Anchor = impl_Watching__anchor before task in
  let late:bool =
    (has_bit after.f_late index <: bool) =. (closed window anchor status now_us <: bool)
  in
  let stopped:bool = status.Hs_sophron_task.Abi.f_stopped && is_watched window in
  let paused:bool =
    ~.stopped ||
    ~.(has_time (impl_Watching__anchor after.f_state task <: t_Anchor).f_since_us <: bool)
  in
  match closes_at window anchor status now_us <: Core_models.Option.t_Option u64 with
  | Core_models.Option.Option_Some closes ->
    (match after.f_next_us <: Core_models.Option.t_Option u64 with
      | Core_models.Option.Option_Some next -> late && paused && next <=. closes
      | _ -> false)
  | _ -> late && paused

/// Tells whether `tick` obeys the window rules for task `index` when it has checked the tasks below
/// `done` (SPH-PROC-052). A checked task obeys [`checked_task_obeys`]. A task not yet checked keeps
/// its anchor and is not late.
let tick_obeys
      (watch: t_Watch)
      (state: t_Watching)
      (statuses: t_Array Hs_sophron_task.Abi.t_TaskStatus (mk_usize 32))
      (now_us: u64)
      (result: t_Tick)
      (index: u8)
      (done: usize)
    : bool =
  if
    (Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve index <: usize) >=.
    Hs_sophron_task.Capacity.v_MAX_TASKS
  then true
  else
    let task:Hs_sophron_task.Abi.t_TaskIndex =
      Hs_sophron_task.Abi.TaskIndex index <: Hs_sophron_task.Abi.t_TaskIndex
    in
    if
      (Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve index <: usize) >=.
      done
    then
      ~.(has_bit result.f_late index <: bool) &&
      same_anchor (impl_Watching__anchor result.f_state task <: t_Anchor)
        (impl_Watching__anchor state task <: t_Anchor)
    else
      checked_task_obeys watch
        state
        (statuses.[ Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve index
            <:
            usize ]
          <:
          Hs_sophron_task.Abi.t_TaskStatus)
        now_us
        result
        index

/// Tells whether `next_us` is the close time of task `index` after the check (SPH-PROC-052).
let next_is_close_of
      (watch: t_Watch)
      (state: t_Watching)
      (statuses: t_Array Hs_sophron_task.Abi.t_TaskStatus (mk_usize 32))
      (now_us next_us: u64)
      (index: u8)
    : bool =
  if
    (Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve index <: usize) >=.
    Hs_sophron_task.Capacity.v_MAX_TASKS
  then false
  else
    let task:Hs_sophron_task.Abi.t_TaskIndex =
      Hs_sophron_task.Abi.TaskIndex index <: Hs_sophron_task.Abi.t_TaskIndex
    in
    same_time (closes_at (impl_Watch__window watch task <: Core_models.Option.t_Option t_WatchWindow
          )
          (impl_Watching__anchor state task <: t_Anchor)
          (statuses.[ Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve index
              <:
              usize ]
            <:
            Hs_sophron_task.Abi.t_TaskStatus)
          now_us
        <:
        Core_models.Option.t_Option u64)
      (Core_models.Option.Option_Some next_us <: Core_models.Option.t_Option u64)

#push-options "--z3rlimit 200 --split_queries always"

/// Checks the window of each watched task at `now_us`, with the state of each task that the task
/// state query gives (SPH-SUP-022, SPH-SUP-023). A stopped task has no window. A task that the
/// check finds running in a new generation, or for the first time, starts its first window.
let tick
      (watch: t_Watch)
      (state: t_Watching)
      (statuses: t_Array Hs_sophron_task.Abi.t_TaskStatus (mk_usize 32))
      (now_us: u64)
    : Prims.Pure t_Tick
      Prims.l_True
      (ensures
        fun result ->
          let result:t_Tick = result in
          b2t ((~.state.f_failed <: bool) || result.f_state.f_failed) /\
          (forall (index: u8).
              b2t
              (tick_obeys watch
                  state
                  statuses
                  now_us
                  result
                  index
                  Hs_sophron_task.Capacity.v_MAX_TASKS
                <:
                bool)) /\
          (b2t (has_time result.f_next_us <: bool) ==>
            (exists (index: u8).
                let next_us:u64 = time_or_zero result.f_next_us in
                b2t (next_is_close_of watch state statuses now_us next_us index <: bool)))) =
  let result:t_Tick =
    {
      f_late = mk_u32 0;
      f_next_us = Core_models.Option.Option_None <: Core_models.Option.t_Option u64;
      f_state = state
    }
    <:
    t_Tick
  in
  Rust_primitives.Hax.Folds.fold_range (mk_usize 0)
    Hs_sophron_task.Capacity.v_MAX_TASKS
    (fun result index ->
        let result:t_Tick = result in
        let index:usize = index in
        b2t ((~.state.f_failed <: bool) || result.f_state.f_failed) /\
        (forall (task: u8). b2t (tick_obeys watch state statuses now_us result task index <: bool)) /\
        (b2t (has_time result.f_next_us <: bool) ==>
          (exists (task: u8).
              b2t
              ((Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve task <: usize
                ) <.
                index
                <:
                bool) /\
              b2t
              (next_is_close_of watch
                  state
                  statuses
                  now_us
                  (time_or_zero result.f_next_us <: u64)
                  task
                <:
                bool))))
    result
    (fun result index ->
        let result:t_Tick = result in
        let index:usize = index in
        match
          (Core_models.Convert.f_try_from #u8 #usize #FStar.Tactics.Typeclasses.solve index
            <:
            Core_models.Result.t_Result u8 Core_models.Num.Error.t_TryFromIntError),
          (Core_models.Slice.impl__get #Hs_sophron_task.Abi.t_TaskStatus
              #usize
              (statuses <: t_Slice Hs_sophron_task.Abi.t_TaskStatus)
              index
            <:
            Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskStatus)
          <:
          (Core_models.Result.t_Result u8 Core_models.Num.Error.t_TryFromIntError &
            Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskStatus)
        with
        | Core_models.Result.Result_Ok task, Core_models.Option.Option_Some status ->
          let result:t_Tick =
            tick_task watch
              result
              (Hs_sophron_task.Abi.TaskIndex task <: Hs_sophron_task.Abi.t_TaskIndex)
              status
              now_us
          in
          result
        | _ -> result)

#pop-options
