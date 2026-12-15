module Hs_sophron_kernel.Config
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

let _ =
  (* This module has implicit dependencies, here we make them explicit. *)
  (* The implicit dependencies arise from typeclasses instances. *)
  let open Hs_sophron_table.Layout in
  let open Hs_sophron_task.Abi in
  ()

/// The maximum number of interrupts of one core: the interrupt capacity (SPH-KRN-004,
/// SPH-KRN-087).
let v_MAX_IRQS: usize = Hs_sophron_task.Capacity.v_MAX_INTERRUPTS

/// A rule of SPH-KRN-004 that the image table breaks.
type t_ConfigError =
  | ConfigError_Table : Hs_sophron_table.Read.t_ParseError -> t_ConfigError
  | ConfigError_TaskCount : t_ConfigError
  | ConfigError_IrqCount : t_ConfigError
  | ConfigError_Capacity : t_ConfigError
  | ConfigError_PriorityOrder : t_ConfigError
  | ConfigError_BandOrder : t_ConfigError
  | ConfigError_Supervisor : t_ConfigError
  | ConfigError_ZeroBudget : t_ConfigError
  | ConfigError_Period : t_ConfigError
  | ConfigError_SendPermission : t_ConfigError
  | ConfigError_PostPermission : t_ConfigError
  | ConfigError_Irq : t_ConfigError
  | ConfigError_Grant : t_ConfigError

let impl_3: Core_models.Clone.t_Clone t_ConfigError =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_4': Core_models.Marker.t_Copy t_ConfigError

unfold
let impl_4 = impl_4'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_5': Core_models.Fmt.t_Debug t_ConfigError

unfold
let impl_5 = impl_5'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_6': Core_models.Marker.t_StructuralPartialEq t_ConfigError

unfold
let impl_6 = impl_6'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_7': Core_models.Cmp.t_PartialEq t_ConfigError t_ConfigError

unfold
let impl_7 = impl_7'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_8': Core_models.Cmp.t_Eq t_ConfigError

unfold
let impl_8 = impl_8'

/// The configuration of one task.
type t_TaskConfig = {
  f_band:Hs_sophron_table.Layout.t_Band;
  f_priority:u8;
  f_budget_us:u64;
  f_period_us:u64;
  f_period_budget_us:u64;
  f_send_mask:u32;
  f_post_mask:u32;
  f_grants:u8
}

let impl_9: Core_models.Clone.t_Clone t_TaskConfig =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_10': Core_models.Marker.t_Copy t_TaskConfig

unfold
let impl_10 = impl_10'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_11': Core_models.Fmt.t_Debug t_TaskConfig

unfold
let impl_11 = impl_11'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_12': Core_models.Marker.t_StructuralPartialEq t_TaskConfig

unfold
let impl_12 = impl_12'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_13': Core_models.Cmp.t_PartialEq t_TaskConfig t_TaskConfig

unfold
let impl_13 = impl_13'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_14': Core_models.Cmp.t_Eq t_TaskConfig

unfold
let impl_14 = impl_14'

let impl_TaskConfig__UNUSED: t_TaskConfig =
  {
    f_band = Hs_sophron_table.Layout.Band_Qm <: Hs_sophron_table.Layout.t_Band;
    f_priority = Core_models.Num.impl_u8__MAX;
    f_budget_us = mk_u64 0;
    f_period_us = mk_u64 0;
    f_period_budget_us = mk_u64 0;
    f_send_mask = mk_u32 0;
    f_post_mask = mk_u32 0;
    f_grants = mk_u8 0
  }
  <:
  t_TaskConfig

let impl_TaskConfig__from_entry (entry: Hs_sophron_table.Layout.t_TaskEntry) : t_TaskConfig =
  {
    f_band = entry.Hs_sophron_table.Layout.f_band;
    f_priority = entry.Hs_sophron_table.Layout.f_priority;
    f_budget_us
    =
    Core_models.Convert.f_from #u64
      #u32
      #FStar.Tactics.Typeclasses.solve
      entry.Hs_sophron_table.Layout.f_budget_us;
    f_period_us
    =
    Core_models.Convert.f_from #u64
      #u32
      #FStar.Tactics.Typeclasses.solve
      entry.Hs_sophron_table.Layout.f_period_us;
    f_period_budget_us
    =
    Core_models.Convert.f_from #u64
      #u32
      #FStar.Tactics.Typeclasses.solve
      entry.Hs_sophron_table.Layout.f_period_budget_us;
    f_send_mask = entry.Hs_sophron_table.Layout.f_send_mask;
    f_post_mask = entry.Hs_sophron_table.Layout.f_post_mask;
    f_grants = entry.Hs_sophron_table.Layout.f_grants
  }
  <:
  t_TaskConfig

/// The configuration of one interrupt.
type t_IrqConfig = {
  f_irq:u8;
  f_owner:Hs_sophron_task.Abi.t_TaskIndex;
  f_bits:u32
}

let impl_15: Core_models.Clone.t_Clone t_IrqConfig =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_16': Core_models.Marker.t_Copy t_IrqConfig

unfold
let impl_16 = impl_16'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_17': Core_models.Fmt.t_Debug t_IrqConfig

unfold
let impl_17 = impl_17'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_18': Core_models.Marker.t_StructuralPartialEq t_IrqConfig

unfold
let impl_18 = impl_18'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_19': Core_models.Cmp.t_PartialEq t_IrqConfig t_IrqConfig

unfold
let impl_19 = impl_19'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_20': Core_models.Cmp.t_Eq t_IrqConfig

unfold
let impl_20 = impl_20'

let impl_IrqConfig__UNUSED: t_IrqConfig =
  {
    f_irq = mk_u8 0;
    f_owner = Hs_sophron_task.Abi.TaskIndex (mk_u8 0) <: Hs_sophron_task.Abi.t_TaskIndex;
    f_bits = mk_u32 0
  }
  <:
  t_IrqConfig

/// A kernel configuration for a capacity of `N` tasks. [`Config::validate`] checks the rules of
/// SPH-KRN-004 on it. A task mask has 32 bits, so a capacity above [`MAX_TASKS`] holds no more
/// tasks than [`MAX_TASKS`].
type t_Config (v_N: usize) = {
  f_task_count:u8;
  f_tasks:t_Array t_TaskConfig v_N;
  f_irq_count:u8;
  f_irqs:t_Array t_IrqConfig (mk_usize 32);
  f_supervisor:Hs_sophron_task.Abi.t_TaskIndex;
  f_fault_bits:u32;
  f_debug_image:bool
}

let impl_21 (v_N: usize) : Core_models.Clone.t_Clone (t_Config v_N) =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_22': v_N: usize -> Core_models.Marker.t_Copy (t_Config v_N)

unfold
let impl_22 (v_N: usize) = impl_22' v_N

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_23': v_N: usize -> Core_models.Fmt.t_Debug (t_Config v_N)

unfold
let impl_23 (v_N: usize) = impl_23' v_N

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_24': v_N: usize -> Core_models.Marker.t_StructuralPartialEq (t_Config v_N)

unfold
let impl_24 (v_N: usize) = impl_24' v_N

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_25': v_N: usize -> Core_models.Cmp.t_PartialEq (t_Config v_N) (t_Config v_N)

unfold
let impl_25 (v_N: usize) = impl_25' v_N

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_26': v_N: usize -> Core_models.Cmp.t_Eq (t_Config v_N)

unfold
let impl_26 (v_N: usize) = impl_26' v_N

/// An empty configuration, for the halted state.
let impl_2__EMPTY (v_N: usize) : t_Config v_N =
  {
    f_task_count = mk_u8 0;
    f_tasks = Rust_primitives.Hax.repeat impl_TaskConfig__UNUSED v_N;
    f_irq_count = mk_u8 0;
    f_irqs = Rust_primitives.Hax.repeat impl_IrqConfig__UNUSED (mk_usize 32);
    f_supervisor = Hs_sophron_task.Abi.TaskIndex (mk_u8 0) <: Hs_sophron_task.Abi.t_TaskIndex;
    f_fault_bits = mk_u32 0;
    f_debug_image = false
  }
  <:
  t_Config v_N

/// The largest task count: `N`, but not more than the bits of a task mask.
let impl_2__CAPACITY (v_N: usize) : usize =
  if v_N <. Hs_sophron_task.Capacity.v_MAX_TASKS then v_N else Hs_sophron_task.Capacity.v_MAX_TASKS

/// Gives the table index of an interrupt number, or `None`.
/// The loops of the configuration run over an index, so that hax extracts each of them with
/// its invariant (SPH-PROC-059).
let impl_2__irq_index (v_N: usize) (self: t_Config v_N) (irq: u8)
    : Core_models.Option.t_Option usize =
  let found:Core_models.Option.t_Option usize =
    Core_models.Option.Option_None <: Core_models.Option.t_Option usize
  in
  Rust_primitives.Hax.Folds.fold_range_cf (mk_usize 0)
    (Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve self.f_irq_count
      <:
      usize)
    (fun found temp_1_ ->
        let found:Core_models.Option.t_Option usize = found in
        let _:usize = temp_1_ in
        true)
    found
    (fun found index ->
        let found:Core_models.Option.t_Option usize = found in
        let index:usize = index in
        match
          Core_models.Slice.impl__get #t_IrqConfig #usize (self.f_irqs <: t_Slice t_IrqConfig) index
          <:
          Core_models.Option.t_Option t_IrqConfig
        with
        | Core_models.Option.Option_Some entry ->
          if entry.f_irq =. irq <: bool
          then
            let found:Core_models.Option.t_Option usize =
              Core_models.Option.Option_Some index <: Core_models.Option.t_Option usize
            in
            Core_models.Ops.Control_flow.ControlFlow_Break
            ((), found <: (Prims.unit & Core_models.Option.t_Option usize))
            <:
            Core_models.Ops.Control_flow.t_ControlFlow
              (Prims.unit & Core_models.Option.t_Option usize) (Core_models.Option.t_Option usize)
          else
            Core_models.Ops.Control_flow.ControlFlow_Continue found
            <:
            Core_models.Ops.Control_flow.t_ControlFlow
              (Prims.unit & Core_models.Option.t_Option usize) (Core_models.Option.t_Option usize)
        | _ ->
          Core_models.Ops.Control_flow.ControlFlow_Break
          ((), found <: (Prims.unit & Core_models.Option.t_Option usize))
          <:
          Core_models.Ops.Control_flow.t_ControlFlow
            (Prims.unit & Core_models.Option.t_Option usize) (Core_models.Option.t_Option usize))

/// Tells whether the grants of a task obey SPH-KRN-082 and SPH-KRN-086: a QM task has the fault
/// report only in a debug image that a debug kernel runs, an unclaimed task never has it, and
/// only a safety task has the self-test grant, in each image.
let impl_2__grant_valid (v_N: usize) (self: t_Config v_N) (task: t_TaskConfig) : bool =
  let reports:bool =
    (task.f_grants &. Hs_sophron_table.Layout.v_GRANT_FAULT_REPORT <: u8) <>. mk_u8 0
  in
  let unclaimed_reports:bool =
    task.f_band =. (Hs_sophron_table.Layout.Band_Unclaimed <: Hs_sophron_table.Layout.t_Band) &&
    reports
  in
  let qm_reports:bool =
    task.f_band =. (Hs_sophron_table.Layout.Band_Qm <: Hs_sophron_table.Layout.t_Band) && reports
  in
  let debug:bool = self.f_debug_image && true in
  let tests_itself:bool =
    (task.f_grants &. Hs_sophron_table.Layout.v_GRANT_SELF_TEST <: u8) <>. mk_u8 0
  in
  let lower_band_tests:bool =
    task.f_band <>. (Hs_sophron_table.Layout.Band_Safety <: Hs_sophron_table.Layout.t_Band) &&
    tests_itself
  in
  ~.unclaimed_reports && (~.qm_reports || debug) && ~.lower_band_tests

let impl_2__find_irq_error (v_N: usize) (self: t_Config v_N)
    : Core_models.Option.t_Option t_ConfigError =
  match
    Rust_primitives.Hax.Folds.fold_range_return (mk_usize 0)
      (Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve self.f_irq_count
        <:
        usize)
      (fun temp_0_ temp_1_ ->
          let _:Prims.unit = temp_0_ in
          let _:usize = temp_1_ in
          true)
      ()
      (fun temp_0_ index ->
          let _:Prims.unit = temp_0_ in
          let index:usize = index in
          match
            Core_models.Slice.impl__get #t_IrqConfig
              #usize
              (self.f_irqs <: t_Slice t_IrqConfig)
              index
            <:
            Core_models.Option.t_Option t_IrqConfig
          with
          | Core_models.Option.Option_Some entry ->
            let owner_known:bool = entry.f_owner.Hs_sophron_task.Abi._0 <. self.f_task_count in
            let first_with_number:bool =
              (impl_2__irq_index v_N self entry.f_irq <: Core_models.Option.t_Option usize) =.
              (Core_models.Option.Option_Some index <: Core_models.Option.t_Option usize)
            in
            let valid:bool = owner_known && first_with_number in
            if ~.valid
            then
              Core_models.Ops.Control_flow.ControlFlow_Break
              (Core_models.Ops.Control_flow.ControlFlow_Break
                (Core_models.Option.Option_Some (ConfigError_Irq <: t_ConfigError)
                  <:
                  Core_models.Option.t_Option t_ConfigError)
                <:
                Core_models.Ops.Control_flow.t_ControlFlow
                  (Core_models.Option.t_Option t_ConfigError) (Prims.unit & Prims.unit))
              <:
              Core_models.Ops.Control_flow.t_ControlFlow
                (Core_models.Ops.Control_flow.t_ControlFlow
                    (Core_models.Option.t_Option t_ConfigError) (Prims.unit & Prims.unit))
                Prims.unit
            else
              Core_models.Ops.Control_flow.ControlFlow_Continue ()
              <:
              Core_models.Ops.Control_flow.t_ControlFlow
                (Core_models.Ops.Control_flow.t_ControlFlow
                    (Core_models.Option.t_Option t_ConfigError) (Prims.unit & Prims.unit))
                Prims.unit
          | _ ->
            Core_models.Ops.Control_flow.ControlFlow_Break
            (Core_models.Ops.Control_flow.ControlFlow_Break
              (Core_models.Option.Option_Some (ConfigError_IrqCount <: t_ConfigError)
                <:
                Core_models.Option.t_Option t_ConfigError)
              <:
              Core_models.Ops.Control_flow.t_ControlFlow (Core_models.Option.t_Option t_ConfigError)
                (Prims.unit & Prims.unit))
            <:
            Core_models.Ops.Control_flow.t_ControlFlow
              (Core_models.Ops.Control_flow.t_ControlFlow
                  (Core_models.Option.t_Option t_ConfigError) (Prims.unit & Prims.unit)) Prims.unit)
    <:
    Core_models.Ops.Control_flow.t_ControlFlow (Core_models.Option.t_Option t_ConfigError)
      Prims.unit
  with
  | Core_models.Ops.Control_flow.ControlFlow_Break ret -> ret
  | Core_models.Ops.Control_flow.ControlFlow_Continue _ ->
    Core_models.Option.Option_None <: Core_models.Option.t_Option t_ConfigError

/// Checks the rules of SPH-KRN-004 that relate two tasks.
let check_pair
      (index: Hs_sophron_task.Abi.t_TaskIndex)
      (task: t_TaskConfig)
      (other_index: Hs_sophron_task.Abi.t_TaskIndex)
      (other: t_TaskConfig)
    : Core_models.Option.t_Option t_ConfigError =
  let same_task:bool = index =. other_index in
  if same_task
  then
    let sends_to_self:bool =
      (task.f_send_mask &. (Hs_sophron_task.Abi.impl_TaskIndex__bit index <: u32) <: u32) <>.
      mk_u32 0
    in
    if sends_to_self
    then
      Core_models.Option.Option_Some (ConfigError_SendPermission <: t_ConfigError)
      <:
      Core_models.Option.t_Option t_ConfigError
    else Core_models.Option.Option_None <: Core_models.Option.t_Option t_ConfigError
  else
    let lower_band:bool = Hs_sophron_table.Layout.impl_Band__is_above other.f_band task.f_band in
    if lower_band && task.f_priority <. other.f_priority
    then
      Core_models.Option.Option_Some (ConfigError_BandOrder <: t_ConfigError)
      <:
      Core_models.Option.t_Option t_ConfigError
    else
      let may_send:bool =
        (task.f_send_mask &. (Hs_sophron_task.Abi.impl_TaskIndex__bit other_index <: u32) <: u32) <>.
        mk_u32 0
      in
      if may_send && other.f_priority >. task.f_priority
      then
        Core_models.Option.Option_Some (ConfigError_SendPermission <: t_ConfigError)
        <:
        Core_models.Option.t_Option t_ConfigError
      else
        let may_post:bool =
          (task.f_post_mask &. (Hs_sophron_task.Abi.impl_TaskIndex__bit other_index <: u32) <: u32) <>.
          mk_u32 0
        in
        if may_post && lower_band
        then
          Core_models.Option.Option_Some (ConfigError_PostPermission <: t_ConfigError)
          <:
          Core_models.Option.t_Option t_ConfigError
        else Core_models.Option.Option_None <: Core_models.Option.t_Option t_ConfigError

let copy_records (v_N: usize) (table: Hs_sophron_table.Read.t_Table) (config: t_Config v_N)
    : t_Config v_N =
  match
    Rust_primitives.Hax.Folds.fold_range_return (mk_usize 0)
      v_N
      (fun config temp_1_ ->
          let config:t_Config v_N = config in
          let _:usize = temp_1_ in
          true)
      config
      (fun config index ->
          let config:t_Config v_N = config in
          let index:usize = index in
          match
            Core_models.Convert.f_try_from #u8 #usize #FStar.Tactics.Typeclasses.solve index
            <:
            Core_models.Result.t_Result u8 Core_models.Num.Error.t_TryFromIntError
          with
          | Core_models.Result.Result_Ok at ->
            (match
                Hs_sophron_table.Read.impl__task table at
                <:
                Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry
              with
              | Core_models.Option.Option_Some entry ->
                let config:t_Config v_N =
                  {
                    config with
                    f_tasks
                    =
                    Rust_primitives.Hax.Monomorphized_update_at.update_at_usize config.f_tasks
                      index
                      (impl_TaskConfig__from_entry entry <: t_TaskConfig)
                  }
                  <:
                  t_Config v_N
                in
                Core_models.Ops.Control_flow.ControlFlow_Continue config
                <:
                Core_models.Ops.Control_flow.t_ControlFlow
                  (Core_models.Ops.Control_flow.t_ControlFlow (t_Config v_N)
                      (Prims.unit & t_Config v_N)) (t_Config v_N)
              | _ ->
                Core_models.Ops.Control_flow.ControlFlow_Continue config
                <:
                Core_models.Ops.Control_flow.t_ControlFlow
                  (Core_models.Ops.Control_flow.t_ControlFlow (t_Config v_N)
                      (Prims.unit & t_Config v_N)) (t_Config v_N))
          | _ ->
            Core_models.Ops.Control_flow.ControlFlow_Break
            (Core_models.Ops.Control_flow.ControlFlow_Break config
              <:
              Core_models.Ops.Control_flow.t_ControlFlow (t_Config v_N) (Prims.unit & t_Config v_N))
            <:
            Core_models.Ops.Control_flow.t_ControlFlow
              (Core_models.Ops.Control_flow.t_ControlFlow (t_Config v_N) (Prims.unit & t_Config v_N)
              ) (t_Config v_N))
    <:
    Core_models.Ops.Control_flow.t_ControlFlow (t_Config v_N) (t_Config v_N)
  with
  | Core_models.Ops.Control_flow.ControlFlow_Break ret -> ret
  | Core_models.Ops.Control_flow.ControlFlow_Continue config ->
    match
      Rust_primitives.Hax.Folds.fold_range_return (mk_usize 0)
        v_MAX_IRQS
        (fun config temp_1_ ->
            let config:t_Config v_N = config in
            let _:usize = temp_1_ in
            true)
        config
        (fun config index ->
            let config:t_Config v_N = config in
            let index:usize = index in
            match
              Core_models.Convert.f_try_from #u8 #usize #FStar.Tactics.Typeclasses.solve index
              <:
              Core_models.Result.t_Result u8 Core_models.Num.Error.t_TryFromIntError
            with
            | Core_models.Result.Result_Ok at ->
              (match
                  Hs_sophron_table.Read.impl__irq table at
                  <:
                  Core_models.Option.t_Option Hs_sophron_table.Layout.t_IrqEntry
                with
                | Core_models.Option.Option_Some entry ->
                  let config:t_Config v_N =
                    {
                      config with
                      f_irqs
                      =
                      Rust_primitives.Hax.Monomorphized_update_at.update_at_usize config.f_irqs
                        index
                        ({
                            f_irq = entry.Hs_sophron_table.Layout.f_irq;
                            f_owner
                            =
                            Hs_sophron_task.Abi.TaskIndex entry.Hs_sophron_table.Layout.f_owner
                            <:
                            Hs_sophron_task.Abi.t_TaskIndex;
                            f_bits = entry.Hs_sophron_table.Layout.f_bits
                          }
                          <:
                          t_IrqConfig)
                    }
                    <:
                    t_Config v_N
                  in
                  Core_models.Ops.Control_flow.ControlFlow_Continue config
                  <:
                  Core_models.Ops.Control_flow.t_ControlFlow
                    (Core_models.Ops.Control_flow.t_ControlFlow (t_Config v_N)
                        (Prims.unit & t_Config v_N)) (t_Config v_N)
                | _ ->
                  Core_models.Ops.Control_flow.ControlFlow_Continue config
                  <:
                  Core_models.Ops.Control_flow.t_ControlFlow
                    (Core_models.Ops.Control_flow.t_ControlFlow (t_Config v_N)
                        (Prims.unit & t_Config v_N)) (t_Config v_N))
            | _ ->
              Core_models.Ops.Control_flow.ControlFlow_Break
              (Core_models.Ops.Control_flow.ControlFlow_Break config
                <:
                Core_models.Ops.Control_flow.t_ControlFlow (t_Config v_N)
                  (Prims.unit & t_Config v_N))
              <:
              Core_models.Ops.Control_flow.t_ControlFlow
                (Core_models.Ops.Control_flow.t_ControlFlow (t_Config v_N)
                    (Prims.unit & t_Config v_N)) (t_Config v_N))
      <:
      Core_models.Ops.Control_flow.t_ControlFlow (t_Config v_N) (t_Config v_N)
    with
    | Core_models.Ops.Control_flow.ControlFlow_Break ret -> ret
    | Core_models.Ops.Control_flow.ControlFlow_Continue loop_res -> loop_res

let table_error
      (result:
          Core_models.Result.t_Result Hs_sophron_table.Read.t_Table
            Hs_sophron_table.Read.t_ParseError)
    : t_ConfigError =
  match
    result
    <:
    Core_models.Result.t_Result Hs_sophron_table.Read.t_Table Hs_sophron_table.Read.t_ParseError
  with
  | Core_models.Result.Result_Err error -> ConfigError_Table error <: t_ConfigError
  | _ -> ConfigError_TaskCount <: t_ConfigError

/// @relation(SPH-KRN-088, scope=function)
/// Decodes the configuration from image table bytes into this value, without the rules of
/// SPH-KRN-004 that relate the records (SPH-KRN-007). The value holds the decoded records when
/// the call gives `Ok`, and is [`Config::EMPTY`] when it gives an error. The decode writes the
/// value in place, so that no configuration is on the stack of the caller (SPH-KRN-089).
/// # Errors
/// Gives an error when the bytes are not an image table, when a capacity that the table states
/// differs from the capacity of the kernel (SPH-KRN-088), or when the counts are outside the
/// capacity of the kernel.
let impl_2__decode (v_N: usize) (self: t_Config v_N) (bytes: t_Slice u8)
    : (t_Config v_N & Core_models.Result.t_Result Prims.unit t_ConfigError) =
  let self:t_Config v_N = impl_2__EMPTY v_N in
  let parsed:Core_models.Result.t_Result Hs_sophron_table.Read.t_Table
    Hs_sophron_table.Read.t_ParseError =
    Hs_sophron_table.Read.impl__parse bytes
  in
  match
    parsed
    <:
    Core_models.Result.t_Result Hs_sophron_table.Read.t_Table Hs_sophron_table.Read.t_ParseError
  with
  | Core_models.Result.Result_Ok table ->
    let header:Hs_sophron_table.Layout.t_TableHeader = Hs_sophron_table.Read.impl__header table in
    let capacities_match:bool =
      header.Hs_sophron_table.Layout.f_task_capacity =. Hs_sophron_task.Capacity.v_TASK_CAPACITY &&
      header.Hs_sophron_table.Layout.f_interrupt_capacity =.
      Hs_sophron_task.Capacity.v_INTERRUPT_CAPACITY
    in
    if ~.capacities_match
    then
      self,
      (Core_models.Result.Result_Err (ConfigError_Capacity <: t_ConfigError)
        <:
        Core_models.Result.t_Result Prims.unit t_ConfigError)
      <:
      (t_Config v_N & Core_models.Result.t_Result Prims.unit t_ConfigError)
    else
      let task_count_ok:bool =
        header.Hs_sophron_table.Layout.f_task_count >=. mk_u8 1 &&
        (Core_models.Convert.f_from #usize
            #u8
            #FStar.Tactics.Typeclasses.solve
            header.Hs_sophron_table.Layout.f_task_count
          <:
          usize) <=.
        (impl_2__CAPACITY v_N <: usize)
      in
      if ~.task_count_ok
      then
        self,
        (Core_models.Result.Result_Err (ConfigError_TaskCount <: t_ConfigError)
          <:
          Core_models.Result.t_Result Prims.unit t_ConfigError)
        <:
        (t_Config v_N & Core_models.Result.t_Result Prims.unit t_ConfigError)
      else
        if
          (Core_models.Convert.f_from #usize
              #u8
              #FStar.Tactics.Typeclasses.solve
              header.Hs_sophron_table.Layout.f_irq_count
            <:
            usize) >.
          v_MAX_IRQS
        then
          self,
          (Core_models.Result.Result_Err (ConfigError_IrqCount <: t_ConfigError)
            <:
            Core_models.Result.t_Result Prims.unit t_ConfigError)
          <:
          (t_Config v_N & Core_models.Result.t_Result Prims.unit t_ConfigError)
        else
          let self:t_Config v_N =
            { self with f_task_count = header.Hs_sophron_table.Layout.f_task_count } <: t_Config v_N
          in
          let self:t_Config v_N =
            { self with f_irq_count = header.Hs_sophron_table.Layout.f_irq_count } <: t_Config v_N
          in
          let self:t_Config v_N =
            {
              self with
              f_supervisor
              =
              Hs_sophron_task.Abi.TaskIndex header.Hs_sophron_table.Layout.f_supervisor
              <:
              Hs_sophron_task.Abi.t_TaskIndex
            }
            <:
            t_Config v_N
          in
          let self:t_Config v_N =
            { self with f_fault_bits = header.Hs_sophron_table.Layout.f_fault_bits } <: t_Config v_N
          in
          let self:t_Config v_N =
            { self with f_debug_image = header.Hs_sophron_table.Layout.f_debug_image }
            <:
            t_Config v_N
          in
          let self:t_Config v_N = copy_records v_N table self in
          self,
          (Core_models.Result.Result_Ok (() <: Prims.unit)
            <:
            Core_models.Result.t_Result Prims.unit t_ConfigError)
          <:
          (t_Config v_N & Core_models.Result.t_Result Prims.unit t_ConfigError)
  | _ ->
    self,
    (Core_models.Result.Result_Err (table_error parsed)
      <:
      Core_models.Result.t_Result Prims.unit t_ConfigError)
    <:
    (t_Config v_N & Core_models.Result.t_Result Prims.unit t_ConfigError)

/// Tells whether the period and the period budget of a task obey SPH-KRN-054: neither is zero, the
/// period budget is not greater than the period, and the budget is not greater than the period
/// budget.
let period_valid (task: t_TaskConfig) : bool =
  let nonzero:bool = task.f_period_us <>. mk_u64 0 && task.f_period_budget_us <>. mk_u64 0 in
  let fits_period:bool = task.f_period_budget_us <=. task.f_period_us in
  let holds_budget:bool = task.f_budget_us <=. task.f_period_budget_us in
  nonzero && fits_period && holds_budget

/// Gives the send mask of task `task` of a configuration, or 0 outside the array.
let send_mask_of (v_N: usize) (config: t_Config v_N) (task: u8) : u32 =
  match
    Core_models.Slice.impl__get #t_TaskConfig
      #usize
      (config.f_tasks <: t_Slice t_TaskConfig)
      (Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve task <: usize)
    <:
    Core_models.Option.t_Option t_TaskConfig
  with
  | Core_models.Option.Option_Some entry -> entry.f_send_mask
  | _ -> mk_u32 0

/// Tells whether the task count of a configuration is one or more, and not more than the capacity
/// of the kernel and of a task mask.
let count_ok (v_N: usize) (config: t_Config v_N) : bool =
  let count:usize =
    Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve config.f_task_count
  in
  count >=. mk_usize 1 && count <=. v_N && count <=. Hs_sophron_task.Capacity.v_MAX_TASKS

/// Gives the count bound of [`count_ok`] in terms of the `u8` count, so that a proof reads it with
/// no integer conversion.
let count_ok_anchor (_: Prims.unit) : Prims.unit = ()

let lemma_count_ok (v_N: usize) (c: Hs_sophron_kernel.Config.t_Config v_N)
    : Lemma (count_ok v_N c ==>
               v c.Hs_sophron_kernel.Config.f_task_count >= 1 /\
               v c.Hs_sophron_kernel.Config.f_task_count <= v v_N /\
               v c.Hs_sophron_kernel.Config.f_task_count <= 32) = ()

/// Tells whether task `task` may send to task `to` only when `to` is a task of the configuration.
let sends_inside (v_N: usize) (config: t_Config v_N) (task to: u8) : bool =
  let count:u8 = config.f_task_count in
  let permitted:bool = Hs_sophron_task.Abi.task_has_bit (send_mask_of v_N config task <: u32) to in
  task >=. count || ~.permitted || to <. count

[@@ "opaque_to_smt"]

/// Tells whether no task of a configuration may send outside it. The predicate is opaque; the
/// lemma after it gives the rule for one pair of tasks.
let sends_ok (v_N: usize) (config: t_Config v_N) : Hax_lib.Prop.t_Prop =
  forall (task: u8). forall (to: u8). b2t (sends_inside v_N config task to <: bool)

let lemma_sends_ok (v_N: usize) (c: Hs_sophron_kernel.Config.t_Config v_N) (task to: u8)
    : Lemma (sends_ok v_N c ==> sends_inside v_N c task to) =
  reveal_opaque (`%sends_ok) (sends_ok v_N c)

/// Tells whether `mask` holds exactly the tasks below `count` that have a bit: the contract of
/// the task mask of a configuration. The lemmas after it prove it for both forms of the mask, and
/// give the send rule that the validation checks with it.
let mask_holds (mask: u32) (count: u8) : Hax_lib.Prop.t_Prop =
  forall (task: u8).
    b2t
    ((Hs_sophron_task.Abi.task_has_bit mask task <: bool) =.
      ((task <. count <: bool) &&
      ((Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve task <: usize) <.
        Hs_sophron_task.Capacity.v_MAX_TASKS
        <:
        bool))
      <:
      bool)

let lemma_mask_all (count: u8)
    : Lemma (requires v count >= 32) (ensures mask_holds (mk_u32 4294967295) count) =
  Classical.forall_intro Hs_sophron_task.Abi.lemma_task_has_bit_all

let lemma_mask_part (count: u8)
    : Lemma (requires v count < 32)
      (ensures mask_holds
        (Core_models.Num.impl_u32__wrapping_sub
          ((Core_models.Convert.f_from #u32 #u8 #FStar.Tactics.Typeclasses.solve (mk_u8 1) <: u32)
            <<! count) (mk_u32 1)) count) =
  Hs_sophron_task.Abi.lemma_task_has_bit_below
    (Core_models.Convert.f_from #u32 #u8 #FStar.Tactics.Typeclasses.solve (mk_u8 1)) count

/// Gives a mask with the bits of the first `count` tasks set.
/// The function compares the count with the capacity and does not call `checked_shl`, because the
/// F\\* library of the hax pin gives no model of `checked_shl` (SPH-PROC-059).
let mask_below (count: u8)
    : Prims.Pure u32
      Prims.l_True
      (ensures
        fun result ->
          let result:u32 = result in
          mask_holds result count) =
  if
    (Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve count <: usize) >=.
    Hs_sophron_task.Capacity.v_MAX_TASKS
  then
    let _:Prims.unit = lemma_mask_all count in
    Core_models.Num.impl_u32__MAX
  else
    let _:Prims.unit = lemma_mask_part count in
    Core_models.Num.impl_u32__wrapping_sub ((Core_models.Convert.f_from #u32
            #u8
            #FStar.Tactics.Typeclasses.solve
            (mk_u8 1)
          <:
          u32) <<!
        count
        <:
        u32)
      (mk_u32 1)

/// Gives the mask of the tasks of the configuration.
let impl_2__task_mask (v_N: usize) (self: t_Config v_N)
    : Prims.Pure u32
      Prims.l_True
      (ensures
        fun result ->
          let result:u32 = result in
          mask_holds result self.f_task_count) = mask_below self.f_task_count

/// Tells whether each task that `mask` holds is below `count`. The lemma after it gives the rule
/// that the check of the send mask against the task mask proves.
let within (mask: u32) (count: u8) : Hax_lib.Prop.t_Prop =
  forall (task: u8).
    b2t (Hs_sophron_task.Abi.task_has_bit mask task <: bool) ==> b2t (task <. count <: bool)

let lemma_sends_within (send: u32) (count: u8) (mask: u32)
    : Lemma
      (requires mask_holds mask count /\ (send &. (~.mask)) =. mk_u32 0)
      (ensures within send count) =
  let each (t: u8) : Lemma (Hs_sophron_task.Abi.task_has_bit send t ==> v t < v count) =
    if v t < 32 then begin
      Hs_sophron_task.Abi.lemma_task_has_bit_and send (~.mask) t;
      Hs_sophron_task.Abi.lemma_task_has_bit_not mask t;
      Hs_sophron_task.Abi.lemma_task_has_bit_zero t
    end
  in
  Classical.forall_intro each

/// Tells whether a check that found no error gives that the send mask `mask` holds only tasks of
/// the configuration.
let no_error_sends_within
      (v_N: usize)
      (config: t_Config v_N)
      (mask: u32)
      (result: Core_models.Option.t_Option t_ConfigError)
    : Hax_lib.Prop.t_Prop =
  match result <: Core_models.Option.t_Option t_ConfigError with
  | Core_models.Option.Option_Some _ -> b2t true
  | _ -> within mask config.f_task_count

/// Tells whether task `task` may send only to tasks of the configuration.
let task_sends_ok (v_N: usize) (config: t_Config v_N) (task: u8) : Hax_lib.Prop.t_Prop =
  forall (to: u8). b2t (sends_inside v_N config task to <: bool)

/// Gives the configuration of task `task`, or `None` outside the configuration: the result of
/// [`Config::task`].
let config_of (v_N: usize) (config: t_Config v_N) (task: u8)
    : Core_models.Option.t_Option t_TaskConfig =
  if task >=. config.f_task_count
  then Core_models.Option.Option_None <: Core_models.Option.t_Option t_TaskConfig
  else
    match
      Core_models.Slice.impl__get #t_TaskConfig
        #usize
        (config.f_tasks <: t_Slice t_TaskConfig)
        (Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve task <: usize)
      <:
      Core_models.Option.t_Option t_TaskConfig
    with
    | Core_models.Option.Option_Some entry ->
      Core_models.Option.Option_Some entry <: Core_models.Option.t_Option t_TaskConfig
    | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option t_TaskConfig

/// Tells whether the result of [`Config::task`] is `expected`.
let config_found (result expected: Core_models.Option.t_Option t_TaskConfig) : Hax_lib.Prop.t_Prop =
  match result <: Core_models.Option.t_Option t_TaskConfig with
  | Core_models.Option.Option_Some found ->
    expected == (Core_models.Option.Option_Some found <: Core_models.Option.t_Option t_TaskConfig)
  | _ -> expected == (Core_models.Option.Option_None <: Core_models.Option.t_Option t_TaskConfig)

/// Gives the configuration of a task, or `None` outside the table.
let impl_2__task (v_N: usize) (self: t_Config v_N) (index: Hs_sophron_task.Abi.t_TaskIndex)
    : Prims.Pure (Core_models.Option.t_Option t_TaskConfig)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option t_TaskConfig = result in
          config_found result
            (config_of v_N self index.Hs_sophron_task.Abi._0
              <:
              Core_models.Option.t_Option t_TaskConfig)) =
  if index.Hs_sophron_task.Abi._0 >=. self.f_task_count
  then Core_models.Option.Option_None <: Core_models.Option.t_Option t_TaskConfig
  else
    Core_models.Slice.impl__get #t_TaskConfig
      #usize
      (self.f_tasks <: t_Slice t_TaskConfig)
      (Hs_sophron_task.Abi.impl_TaskIndex__as_usize index <: usize)

/// Gives the first rule of SPH-KRN-004 that task `index` and another task of the configuration
/// break together, or `None`.
let impl_2__find_pair_error
      (v_N: usize)
      (self: t_Config v_N)
      (index: Hs_sophron_task.Abi.t_TaskIndex)
      (task: t_TaskConfig)
    : Core_models.Option.t_Option t_ConfigError =
  let found:Core_models.Option.t_Option t_ConfigError =
    Core_models.Option.Option_None <: Core_models.Option.t_Option t_ConfigError
  in
  Rust_primitives.Hax.Folds.fold_range (mk_u8 0)
    self.f_task_count
    (fun found temp_1_ ->
        let found:Core_models.Option.t_Option t_ConfigError = found in
        let _:u8 = temp_1_ in
        true)
    found
    (fun found other ->
        let found:Core_models.Option.t_Option t_ConfigError = found in
        let other:u8 = other in
        match found <: Core_models.Option.t_Option t_ConfigError with
        | Core_models.Option.Option_None  ->
          let other_index:Hs_sophron_task.Abi.t_TaskIndex =
            Hs_sophron_task.Abi.TaskIndex other <: Hs_sophron_task.Abi.t_TaskIndex
          in
          (match impl_2__task v_N self other_index <: Core_models.Option.t_Option t_TaskConfig with
            | Core_models.Option.Option_Some other ->
              let found:Core_models.Option.t_Option t_ConfigError =
                check_pair index task other_index other
              in
              found
            | _ ->
              let found:Core_models.Option.t_Option t_ConfigError =
                Core_models.Option.Option_Some (ConfigError_TaskCount <: t_ConfigError)
                <:
                Core_models.Option.t_Option t_ConfigError
              in
              found)
        | _ -> found)

let impl_2__check_task
      (v_N: usize)
      (self: t_Config v_N)
      (index: Hs_sophron_task.Abi.t_TaskIndex)
      (task: t_TaskConfig)
    : Prims.Pure (Core_models.Option.t_Option t_ConfigError)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option t_ConfigError = result in
          no_error_sends_within v_N self task.f_send_mask result) =
  if task.f_priority <>. index.Hs_sophron_task.Abi._0
  then
    Core_models.Option.Option_Some (ConfigError_PriorityOrder <: t_ConfigError)
    <:
    Core_models.Option.t_Option t_ConfigError
  else
    if task.f_budget_us =. mk_u64 0
    then
      Core_models.Option.Option_Some (ConfigError_ZeroBudget <: t_ConfigError)
      <:
      Core_models.Option.t_Option t_ConfigError
    else
      if ~.(period_valid task <: bool)
      then
        Core_models.Option.Option_Some (ConfigError_Period <: t_ConfigError)
        <:
        Core_models.Option.t_Option t_ConfigError
      else
        if ~.(impl_2__grant_valid v_N self task <: bool)
        then
          Core_models.Option.Option_Some (ConfigError_Grant <: t_ConfigError)
          <:
          Core_models.Option.t_Option t_ConfigError
        else
          let pair_error:Core_models.Option.t_Option t_ConfigError =
            impl_2__find_pair_error v_N self index task
          in
          match pair_error <: Core_models.Option.t_Option t_ConfigError with
          | Core_models.Option.Option_None  ->
            let table_mask:u32 = mask_below self.f_task_count in
            let sends_outside:bool =
              (task.f_send_mask &. (~.table_mask <: u32) <: u32) <>. mk_u32 0
            in
            if sends_outside
            then
              Core_models.Option.Option_Some (ConfigError_SendPermission <: t_ConfigError)
              <:
              Core_models.Option.t_Option t_ConfigError
            else
              let _:Prims.unit = lemma_sends_within task.f_send_mask self.f_task_count table_mask in
              let posts_outside:bool =
                (task.f_post_mask &. (~.table_mask <: u32) <: u32) <>. mk_u32 0
              in
              if posts_outside
              then
                Core_models.Option.Option_Some (ConfigError_PostPermission <: t_ConfigError)
                <:
                Core_models.Option.t_Option t_ConfigError
              else Core_models.Option.Option_None <: Core_models.Option.t_Option t_ConfigError
          | _ -> pair_error

/// Tells whether a check of task `task` that found no error gives its send rule.
let no_error_task_sends_ok
      (v_N: usize)
      (config: t_Config v_N)
      (task: u8)
      (result: Core_models.Option.t_Option t_ConfigError)
    : Hax_lib.Prop.t_Prop =
  match result <: Core_models.Option.t_Option t_ConfigError with
  | Core_models.Option.Option_Some _ -> b2t true
  | _ -> task_sends_ok v_N config task

let impl_2__task_error (v_N: usize) (self: t_Config v_N) (index: Hs_sophron_task.Abi.t_TaskIndex)
    : Prims.Pure (Core_models.Option.t_Option t_ConfigError)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option t_ConfigError = result in
          no_error_task_sends_ok v_N self index.Hs_sophron_task.Abi._0 result) =
  match impl_2__task v_N self index <: Core_models.Option.t_Option t_TaskConfig with
  | Core_models.Option.Option_Some task -> impl_2__check_task v_N self index task
  | _ ->
    Core_models.Option.Option_Some (ConfigError_TaskCount <: t_ConfigError)
    <:
    Core_models.Option.t_Option t_ConfigError

/// Tells whether a check of the tasks below `done` that found no error gives the send rule of
/// each of them.
let sends_ok_below
      (v_N: usize)
      (config: t_Config v_N)
      (found: Core_models.Option.t_Option t_ConfigError)
      (done: u8)
    : Hax_lib.Prop.t_Prop =
  match found <: Core_models.Option.t_Option t_ConfigError with
  | Core_models.Option.Option_Some _ -> b2t true
  | _ -> forall (task: u8). b2t (task <. done <: bool) ==> task_sends_ok v_N config task

/// Tells whether a check of the configuration that found no error gives the send rule of each
/// task of it. hax writes [`Config::find_task_error`] and [`Config::find_error`] after it, and the
/// options after it raise the resource limit of their proofs until [`validated_ok`]. The proof of the
/// loop invariant needs more than the default limit when F\* checks this module on its own. hax gives
/// a method of an `impl` block no options of its own, so the options go on the functions around it.
let no_error_sends_ok
      (v_N: usize)
      (config: t_Config v_N)
      (result: Core_models.Option.t_Option t_ConfigError)
    : Hax_lib.Prop.t_Prop = sends_ok_below v_N config result config.f_task_count

#push-options "--z3rlimit 60"

let impl_2__find_task_error (v_N: usize) (self: t_Config v_N)
    : Prims.Pure (Core_models.Option.t_Option t_ConfigError)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option t_ConfigError = result in
          no_error_sends_ok v_N self result) =
  let found:Core_models.Option.t_Option t_ConfigError =
    Core_models.Option.Option_None <: Core_models.Option.t_Option t_ConfigError
  in
  Rust_primitives.Hax.Folds.fold_range (mk_u8 0)
    self.f_task_count
    (fun found index ->
        let found:Core_models.Option.t_Option t_ConfigError = found in
        let index:u8 = index in
        sends_ok_below v_N self found index)
    found
    (fun found index ->
        let found:Core_models.Option.t_Option t_ConfigError = found in
        let index:u8 = index in
        match found <: Core_models.Option.t_Option t_ConfigError with
        | Core_models.Option.Option_None  ->
          let found:Core_models.Option.t_Option t_ConfigError =
            impl_2__task_error v_N
              self
              (Hs_sophron_task.Abi.TaskIndex index <: Hs_sophron_task.Abi.t_TaskIndex)
          in
          found
        | _ -> found)

let impl_2__find_error (v_N: usize) (self: t_Config v_N)
    : Prims.Pure (Core_models.Option.t_Option t_ConfigError)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option t_ConfigError = result in
          no_error_sends_ok v_N self result) =
  let task_error:Core_models.Option.t_Option t_ConfigError = impl_2__find_task_error v_N self in
  match task_error <: Core_models.Option.t_Option t_ConfigError with
  | Core_models.Option.Option_None  ->
    (match impl_2__task v_N self self.f_supervisor <: Core_models.Option.t_Option t_TaskConfig with
      | Core_models.Option.Option_Some supervisor ->
        if
          supervisor.f_band <>.
          (Hs_sophron_table.Layout.Band_Safety <: Hs_sophron_table.Layout.t_Band)
        then
          Core_models.Option.Option_Some (ConfigError_Supervisor <: t_ConfigError)
          <:
          Core_models.Option.t_Option t_ConfigError
        else impl_2__find_irq_error v_N self
      | _ ->
        Core_models.Option.Option_Some (ConfigError_Supervisor <: t_ConfigError)
        <:
        Core_models.Option.t_Option t_ConfigError)
  | _ -> task_error

#pop-options

/// Tells whether a validation result that accepts a configuration gives a valid task count and no
/// send permission outside the configuration. The lemma after it gives both from the checks of
/// [`Config::validate`].
let validated_ok
      (v_N: usize)
      (config: t_Config v_N)
      (result: Core_models.Result.t_Result Prims.unit t_ConfigError)
    : Hax_lib.Prop.t_Prop =
  match result <: Core_models.Result.t_Result Prims.unit t_ConfigError with
  | Core_models.Result.Result_Ok () -> b2t (count_ok v_N config <: bool) /\ sends_ok v_N config
  | _ -> b2t true

let lemma_validated (v_N: usize) (c: t_Config v_N)
    : Lemma
      (requires
        v c.f_task_count >= 1 /\ v c.f_task_count <= v (impl_2__CAPACITY v_N) /\
        no_error_sends_ok v_N c Core_models.Option.Option_None)
      (ensures validated_ok v_N c (Core_models.Result.Result_Ok ())) =
  assert (v (impl_2__CAPACITY v_N) <= v v_N /\ v (impl_2__CAPACITY v_N) <= 32);
  reveal_opaque (`%sends_ok) (sends_ok v_N c);
  let each (task to: u8) : Lemma (sends_inside v_N c task to) =
    if v task < v c.f_task_count then assert (task_sends_ok v_N c task)
  in
  Classical.forall_intro_2 each

/// Checks the rules of SPH-KRN-004 on the configuration (SPH-KRN-007).
/// # Errors
/// Gives the first rule of SPH-KRN-004 that the configuration breaks.
let impl_2__validate (v_N: usize) (self: t_Config v_N)
    : Prims.Pure (Core_models.Result.t_Result Prims.unit t_ConfigError)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Result.t_Result Prims.unit t_ConfigError = result in
          validated_ok v_N self result) =
  let task_count_ok:bool =
    self.f_task_count >=. mk_u8 1 &&
    (Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve self.f_task_count
      <:
      usize) <=.
    (impl_2__CAPACITY v_N <: usize)
  in
  if ~.task_count_ok
  then
    Core_models.Result.Result_Err (ConfigError_TaskCount <: t_ConfigError)
    <:
    Core_models.Result.t_Result Prims.unit t_ConfigError
  else
    if
      (Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve self.f_irq_count
        <:
        usize) >.
      v_MAX_IRQS
    then
      Core_models.Result.Result_Err (ConfigError_IrqCount <: t_ConfigError)
      <:
      Core_models.Result.t_Result Prims.unit t_ConfigError
    else
      match impl_2__find_error v_N self <: Core_models.Option.t_Option t_ConfigError with
      | Core_models.Option.Option_Some error ->
        Core_models.Result.Result_Err error <: Core_models.Result.t_Result Prims.unit t_ConfigError
      | _ ->
        let _:Prims.unit = lemma_validated v_N self in
        Core_models.Result.Result_Ok (() <: Prims.unit)
        <:
        Core_models.Result.t_Result Prims.unit t_ConfigError
