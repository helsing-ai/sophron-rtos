module Hs_sophron_kernel.Event
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

/// What happened.
type t_EventKind =
  | EventKind_Boot { f_device_id:Core_models.Option.t_Option Hs_sophron_task.Abi.t_DeviceId }: t_EventKind
  | EventKind_Syscall {
    f_task:Hs_sophron_task.Abi.t_TaskIndex;
    f_call:Hs_sophron_task.Abi.t_Syscall
  }: t_EventKind
  | EventKind_Alarm : t_EventKind
  | EventKind_Interrupt { f_irq:u8 }: t_EventKind
  | EventKind_Fault {
    f_task:Hs_sophron_task.Abi.t_TaskIndex;
    f_kind:Hs_sophron_task.Abi.t_FaultKind
  }: t_EventKind

let impl_1: Core_models.Clone.t_Clone t_EventKind =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_2': Core_models.Marker.t_Copy t_EventKind

unfold
let impl_2 = impl_2'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_3': Core_models.Fmt.t_Debug t_EventKind

unfold
let impl_3 = impl_3'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_4': Core_models.Marker.t_StructuralPartialEq t_EventKind

unfold
let impl_4 = impl_4'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_5': Core_models.Cmp.t_PartialEq t_EventKind t_EventKind

unfold
let impl_5 = impl_5'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_6': Core_models.Cmp.t_Eq t_EventKind

unfold
let impl_6 = impl_6'

/// One event with the monotonic time at which it occurred.
type t_Event = {
  f_time_us:u64;
  f_kind:t_EventKind
}

let impl_7: Core_models.Clone.t_Clone t_Event =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_8': Core_models.Marker.t_Copy t_Event

unfold
let impl_8 = impl_8'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_9': Core_models.Fmt.t_Debug t_Event

unfold
let impl_9 = impl_9'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_10': Core_models.Marker.t_StructuralPartialEq t_Event

unfold
let impl_10 = impl_10'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_11': Core_models.Cmp.t_PartialEq t_Event t_Event

unfold
let impl_11 = impl_11'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_12': Core_models.Cmp.t_Eq t_Event

unfold
let impl_12 = impl_12'

/// A copy of bytes from the outbox of one task to the inbox of another task (SPH-KRN-002). The
/// kernel core decides it; the shim copies the bytes.
type t_Transfer = {
  f_from:Hs_sophron_task.Abi.t_TaskIndex;
  f_to:Hs_sophron_task.Abi.t_TaskIndex;
  f_len:u16
}

let impl_13: Core_models.Clone.t_Clone t_Transfer =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_14': Core_models.Marker.t_Copy t_Transfer

unfold
let impl_14 = impl_14'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_15': Core_models.Fmt.t_Debug t_Transfer

unfold
let impl_15 = impl_15'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_16': Core_models.Marker.t_StructuralPartialEq t_Transfer

unfold
let impl_16 = impl_16'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_17': Core_models.Cmp.t_PartialEq t_Transfer t_Transfer

unfold
let impl_17 = impl_17'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_18': Core_models.Cmp.t_Eq t_Transfer

unfold
let impl_18 = impl_18'

/// What the shim shall do before it gives the next event.
type t_Outcome = {
  f_run:Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex;
  f_result:Core_models.Option.t_Option Hs_sophron_task.Abi.t_SyscallReturn;
  f_transfer:Core_models.Option.t_Option t_Transfer;
  f_alarm_us:Core_models.Option.t_Option u64;
  f_masked_irqs:u32;
  f_reset:u32;
  f_safe_state:bool
}

let impl_19: Core_models.Clone.t_Clone t_Outcome =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_20': Core_models.Marker.t_Copy t_Outcome

unfold
let impl_20 = impl_20'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_21': Core_models.Fmt.t_Debug t_Outcome

unfold
let impl_21 = impl_21'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_22': Core_models.Marker.t_StructuralPartialEq t_Outcome

unfold
let impl_22 = impl_22'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_23': Core_models.Cmp.t_PartialEq t_Outcome t_Outcome

unfold
let impl_23 = impl_23'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_24': Core_models.Cmp.t_Eq t_Outcome

unfold
let impl_24 = impl_24'

/// The outcome of the halted state (SPH-KRN-062).
let impl_Outcome__SAFE: t_Outcome =
  {
    f_run
    =
    Core_models.Option.Option_None <: Core_models.Option.t_Option Hs_sophron_task.Abi.t_TaskIndex;
    f_result
    =
    Core_models.Option.Option_None
    <:
    Core_models.Option.t_Option Hs_sophron_task.Abi.t_SyscallReturn;
    f_transfer = Core_models.Option.Option_None <: Core_models.Option.t_Option t_Transfer;
    f_alarm_us = Core_models.Option.Option_None <: Core_models.Option.t_Option u64;
    f_masked_irqs = Core_models.Num.impl_u32__MAX;
    f_reset = mk_u32 0;
    f_safe_state = true
  }
  <:
  t_Outcome

/// A violation of the shim contract (SPH-KRN-006).
type t_ContractViolation =
  | ContractViolation_EventBeforeBoot : t_ContractViolation
  | ContractViolation_SecondBoot : t_ContractViolation
  | ContractViolation_TimeWentBack : t_ContractViolation
  | ContractViolation_WrongTask : t_ContractViolation
  | ContractViolation_UnknownIrq : t_ContractViolation
  | ContractViolation_MaskedIrq : t_ContractViolation

let t_ContractViolation_cast_to_repr (x: t_ContractViolation) : isize =
  match x <: t_ContractViolation with
  | ContractViolation_EventBeforeBoot  -> mk_isize 0
  | ContractViolation_SecondBoot  -> mk_isize 1
  | ContractViolation_TimeWentBack  -> mk_isize 2
  | ContractViolation_WrongTask  -> mk_isize 3
  | ContractViolation_UnknownIrq  -> mk_isize 4
  | ContractViolation_MaskedIrq  -> mk_isize 5

let impl_25: Core_models.Clone.t_Clone t_ContractViolation =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_26': Core_models.Marker.t_Copy t_ContractViolation

unfold
let impl_26 = impl_26'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_27': Core_models.Fmt.t_Debug t_ContractViolation

unfold
let impl_27 = impl_27'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_28': Core_models.Marker.t_StructuralPartialEq t_ContractViolation

unfold
let impl_28 = impl_28'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_29': Core_models.Cmp.t_PartialEq t_ContractViolation t_ContractViolation

unfold
let impl_29 = impl_29'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_30': Core_models.Cmp.t_Eq t_ContractViolation

unfold
let impl_30 = impl_30'

/// Why the kernel halted.
type t_HaltReason =
  | HaltReason_NotLoaded : t_HaltReason
  | HaltReason_Config : Hs_sophron_kernel.Config.t_ConfigError -> t_HaltReason
  | HaltReason_Contract : t_ContractViolation -> t_HaltReason
  | HaltReason_SafetyFault {
    f_task:Hs_sophron_task.Abi.t_TaskIndex;
    f_kind:Hs_sophron_task.Abi.t_FaultKind
  }: t_HaltReason

let impl_31: Core_models.Clone.t_Clone t_HaltReason =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_32': Core_models.Marker.t_Copy t_HaltReason

unfold
let impl_32 = impl_32'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_33': Core_models.Fmt.t_Debug t_HaltReason

unfold
let impl_33 = impl_33'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_34': Core_models.Marker.t_StructuralPartialEq t_HaltReason

unfold
let impl_34 = impl_34'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_35': Core_models.Cmp.t_PartialEq t_HaltReason t_HaltReason

unfold
let impl_35 = impl_35'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_36': Core_models.Cmp.t_Eq t_HaltReason

unfold
let impl_36 = impl_36'
