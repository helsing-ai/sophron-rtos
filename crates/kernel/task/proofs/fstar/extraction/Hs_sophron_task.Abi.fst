module Hs_sophron_task.Abi
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

/// The maximum payload of a request or a reply in bytes (SPH-KRN-005).
let v_MAX_PAYLOAD: usize = mk_usize 128

/// The position of a task in the task table.
type t_TaskIndex = | TaskIndex : u8 -> t_TaskIndex

let impl_3: Core_models.Clone.t_Clone t_TaskIndex =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_4': Core_models.Marker.t_Copy t_TaskIndex

unfold
let impl_4 = impl_4'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_5': Core_models.Fmt.t_Debug t_TaskIndex

unfold
let impl_5 = impl_5'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_6': Core_models.Marker.t_StructuralPartialEq t_TaskIndex

unfold
let impl_6 = impl_6'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_7': Core_models.Cmp.t_PartialEq t_TaskIndex t_TaskIndex

unfold
let impl_7 = impl_7'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_8': Core_models.Cmp.t_Eq t_TaskIndex

unfold
let impl_8 = impl_8'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_9': Core_models.Cmp.t_PartialOrd t_TaskIndex t_TaskIndex

unfold
let impl_9 = impl_9'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_10': Core_models.Cmp.t_Ord t_TaskIndex

unfold
let impl_10 = impl_10'

/// Gives the index as a `usize`, for table access.
let impl_TaskIndex__as_usize (self: t_TaskIndex) : usize =
  Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve self._0

/// Gives the bit of this task in a task mask, or 0 when the index is not below the task
/// capacity (SPH-KRN-087).
let impl_TaskIndex__bit (self: t_TaskIndex) : u32 =
  if
    (Core_models.Convert.f_from #usize #u8 #FStar.Tactics.Typeclasses.solve self._0 <: usize) >=.
    Hs_sophron_task.Capacity.v_MAX_TASKS
  then mk_u32 0
  else
    (Core_models.Convert.f_from #u32 #u8 #FStar.Tactics.Typeclasses.solve (mk_u8 1) <: u32) <<!
    self._0

/// Tells whether the bit of task `task` is set in a task mask (SPH-PROC-059). A task at or past
/// the task capacity has no bit. The lemmas after it give F\* the bit rules of `&`, `|`, `!` and
/// [`TaskIndex::bit`] at the default task capacity, so that a proof states each task mask task by
/// task; F\* proves each of them.
let task_has_bit (mask: u32) (task: u8) : bool =
  (mask &. (impl_TaskIndex__bit (TaskIndex task <: t_TaskIndex) <: u32) <: u32) <>. mk_u32 0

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

/// The identity of one instance of a task: its index and its restart generation (SPH-KRN-041).
type t_TaskId = {
  f_index:t_TaskIndex;
  f_generation:u16
}

let impl_11: Core_models.Clone.t_Clone t_TaskId =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_12': Core_models.Marker.t_Copy t_TaskId

unfold
let impl_12 = impl_12'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_13': Core_models.Fmt.t_Debug t_TaskId

unfold
let impl_13 = impl_13'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_14': Core_models.Marker.t_StructuralPartialEq t_TaskId

unfold
let impl_14 = impl_14'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_15': Core_models.Cmp.t_PartialEq t_TaskId t_TaskId

unfold
let impl_15 = impl_15'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_16': Core_models.Cmp.t_Eq t_TaskId

unfold
let impl_16 = impl_16'

/// The kind of a task fault (SPH-KRN-060).
type t_FaultKind =
  | FaultKind_MemoryAccess : t_FaultKind
  | FaultKind_IllegalInstruction : t_FaultKind
  | FaultKind_Panic : t_FaultKind
  | FaultKind_BudgetOverrun : t_FaultKind
  | FaultKind_SyscallViolation : t_FaultKind
  | FaultKind_Reported : t_FaultKind

let t_FaultKind_cast_to_repr (x: t_FaultKind) : isize =
  match x <: t_FaultKind with
  | FaultKind_MemoryAccess  -> mk_isize 0
  | FaultKind_IllegalInstruction  -> mk_isize 1
  | FaultKind_Panic  -> mk_isize 2
  | FaultKind_BudgetOverrun  -> mk_isize 3
  | FaultKind_SyscallViolation  -> mk_isize 4
  | FaultKind_Reported  -> mk_isize 5

let impl_17: Core_models.Clone.t_Clone t_FaultKind =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_18': Core_models.Marker.t_Copy t_FaultKind

unfold
let impl_18 = impl_18'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_19': Core_models.Fmt.t_Debug t_FaultKind

unfold
let impl_19 = impl_19'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_20': Core_models.Marker.t_StructuralPartialEq t_FaultKind

unfold
let impl_20 = impl_20'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_21': Core_models.Cmp.t_PartialEq t_FaultKind t_FaultKind

unfold
let impl_21 = impl_21'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_22': Core_models.Cmp.t_Eq t_FaultKind

unfold
let impl_22 = impl_22'

/// Whether a task is stopped, and its generation, as the task state query gives it (SPH-KRN-081).
type t_TaskStatus = {
  f_stopped:bool;
  f_generation:u16
}

let impl_23: Core_models.Clone.t_Clone t_TaskStatus =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_24': Core_models.Marker.t_Copy t_TaskStatus

unfold
let impl_24 = impl_24'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_25': Core_models.Fmt.t_Debug t_TaskStatus

unfold
let impl_25 = impl_25'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_26': Core_models.Marker.t_StructuralPartialEq t_TaskStatus

unfold
let impl_26 = impl_26'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_27': Core_models.Cmp.t_PartialEq t_TaskStatus t_TaskStatus

unfold
let impl_27 = impl_27'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_28': Core_models.Cmp.t_Eq t_TaskStatus

unfold
let impl_28 = impl_28'

/// The result of one step of the self-test list of the target (SPH-SHIM-060).
type t_StepResult = {
  f_step:u8;
  f_passed:bool
}

let impl_29: Core_models.Clone.t_Clone t_StepResult =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_30': Core_models.Marker.t_Copy t_StepResult

unfold
let impl_30 = impl_30'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_31': Core_models.Fmt.t_Debug t_StepResult

unfold
let impl_31 = impl_31'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_32': Core_models.Marker.t_StructuralPartialEq t_StepResult

unfold
let impl_32 = impl_32'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_33': Core_models.Cmp.t_PartialEq t_StepResult t_StepResult

unfold
let impl_33 = impl_33'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_34': Core_models.Cmp.t_Eq t_StepResult

unfold
let impl_34 = impl_34'

/// The largest number of bits of a device ID (SPH-KRN-085).
let v_MAX_DEVICE_ID_BITS: u8 = mk_u8 128

/// The unique ID of a device, which the chip layer reads (SPH-KRN-085, SPH-STK-034). A value holds
/// 1 to 128 bits, has no set bit above its length, and is not erased (SPH-PORT-080).
type t_DeviceId = {
  f_words:t_Array u32 (mk_usize 4);
  f_bits:u8
}

let impl_35: Core_models.Clone.t_Clone t_DeviceId =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_36': Core_models.Marker.t_Copy t_DeviceId

unfold
let impl_36 = impl_36'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_37': Core_models.Fmt.t_Debug t_DeviceId

unfold
let impl_37 = impl_37'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_38': Core_models.Marker.t_StructuralPartialEq t_DeviceId

unfold
let impl_38 = impl_38'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_39': Core_models.Cmp.t_PartialEq t_DeviceId t_DeviceId

unfold
let impl_39 = impl_39'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_40': Core_models.Cmp.t_Eq t_DeviceId

unfold
let impl_40 = impl_40'

/// Gives the words of the ID, bit 0 of the ID in bit 0 of word 0. Each bit above the length is
/// 0.
let impl_DeviceId__words (self: t_DeviceId) : t_Array u32 (mk_usize 4) = self.f_words

/// Gives the length of the ID in bits, from 1 to 128.
let impl_DeviceId__bits (self: t_DeviceId) : u8 = self.f_bits

/// Gives the mask of the bits of an ID of `total` bits in the word that starts at bit `first`.
let word_mask (v_total first: u32) : u32 =
  let rest:u32 = Core_models.Num.impl_u32__saturating_sub v_total first in
  let full:bool = rest >=. mk_u32 32 in
  if full
  then Core_models.Num.impl_u32__MAX
  else
    let empty:bool = rest =. mk_u32 0 in
    if empty
    then mk_u32 0
    else
      Core_models.Num.impl_u32__MAX >>!
      (Core_models.Num.impl_u32__wrapping_sub (mk_u32 32) rest <: u32)

/// Gives the mask of the bits of an ID of `bits` bits in each of its four words.
let masks_of (bits: u8) : t_Array u32 (mk_usize 4) =
  let v_total:u32 = Core_models.Convert.f_from #u32 #u8 #FStar.Tactics.Typeclasses.solve bits in
  let list =
    [
      word_mask v_total (mk_u32 0);
      word_mask v_total (mk_u32 32);
      word_mask v_total (mk_u32 64);
      word_mask v_total (mk_u32 96)
    ]
  in
  FStar.Pervasives.assert_norm (Prims.eq2 (List.Tot.length list) 4);
  Rust_primitives.Hax.array_of_list 4 list

/// Makes a device ID from its words, bit 0 of the ID in bit 0 of word 0, and its length in
/// bits. Gives `None` for a length of 0 or more than 128 bits, for a set bit above the length,
/// and for an erased ID, whose bits are all 0 or all 1 (SPH-PORT-080).
let impl_DeviceId__new (words: t_Array u32 (mk_usize 4)) (bits: u8)
    : Core_models.Option.t_Option t_DeviceId =
  let empty:bool = bits =. mk_u8 0 in
  let too_long:bool = bits >. v_MAX_DEVICE_ID_BITS in
  if empty || too_long
  then Core_models.Option.Option_None <: Core_models.Option.t_Option t_DeviceId
  else
    let masks:t_Array u32 (mk_usize 4) = masks_of bits in
    let (m0: u32), (m1: u32), (m2: u32), (m3: u32) =
      masks.[ mk_usize 0 ], masks.[ mk_usize 1 ], masks.[ mk_usize 2 ], masks.[ mk_usize 3 ]
      <:
      (u32 & u32 & u32 & u32)
    in
    let (w0: u32), (w1: u32), (w2: u32), (w3: u32) =
      words.[ mk_usize 0 ], words.[ mk_usize 1 ], words.[ mk_usize 2 ], words.[ mk_usize 3 ]
      <:
      (u32 & u32 & u32 & u32)
    in
    let outside:u32 =
      (((w0 &. (~.m0 <: u32) <: u32) |. (w1 &. (~.m1 <: u32) <: u32) <: u32) |.
        (w2 &. (~.m2 <: u32) <: u32)
        <:
        u32) |.
      (w3 &. (~.m3 <: u32) <: u32)
    in
    let ones:u32 =
      (((w0 &. m0 <: u32) |. (w1 &. m1 <: u32) <: u32) |. (w2 &. m2 <: u32) <: u32) |.
      (w3 &. m3 <: u32)
    in
    let zeros:u32 =
      ((((~.w0 <: u32) &. m0 <: u32) |. ((~.w1 <: u32) &. m1 <: u32) <: u32) |.
        ((~.w2 <: u32) &. m2 <: u32)
        <:
        u32) |.
      ((~.w3 <: u32) &. m3 <: u32)
    in
    let erased:bool = ones =. mk_u32 0 || zeros =. mk_u32 0 in
    if outside <>. mk_u32 0 || erased
    then Core_models.Option.Option_None <: Core_models.Option.t_Option t_DeviceId
    else
      Core_models.Option.Option_Some ({ f_words = words; f_bits = bits } <: t_DeviceId)
      <:
      Core_models.Option.t_Option t_DeviceId

/// The fault state of each task, as the supervisor reads it (SPH-KRN-064).
type t_FaultRecord = { f_faults:t_Array (Core_models.Option.t_Option t_FaultKind) (mk_usize 32) }

let impl_41: Core_models.Clone.t_Clone t_FaultRecord =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_42': Core_models.Marker.t_Copy t_FaultRecord

unfold
let impl_42 = impl_42'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_43': Core_models.Fmt.t_Debug t_FaultRecord

unfold
let impl_43 = impl_43'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_44': Core_models.Marker.t_StructuralPartialEq t_FaultRecord

unfold
let impl_44 = impl_44'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_45': Core_models.Cmp.t_PartialEq t_FaultRecord t_FaultRecord

unfold
let impl_45 = impl_45'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_46': Core_models.Cmp.t_Eq t_FaultRecord

unfold
let impl_46 = impl_46'

/// A record with no fault.
let impl_FaultRecord__CLEAR: t_FaultRecord =
  {
    f_faults
    =
    Rust_primitives.Hax.repeat (Core_models.Option.Option_None
        <:
        Core_models.Option.t_Option t_FaultKind)
      (mk_usize 32)
  }
  <:
  t_FaultRecord

/// The number of tasks of one part of the fault record: the faults that the result words of one
/// fault query hold (SPH-KRN-064).
let v_FAULT_PART_TASKS: usize = mk_usize 32

/// One part of the fault record, as one fault query gives it (SPH-KRN-064). The query names the
/// part, so the part holds no index: a result of the size of one part keeps each system call
/// result, and each outcome of the kernel core, as small as a record of 32 tasks.
type t_FaultPart = { f_kinds:t_Array (Core_models.Option.t_Option t_FaultKind) (mk_usize 32) }

/// Gives part `part` of the record: the faults of tasks `32 × part` to `32 × part + 31`. A task
/// at or above the task capacity has no fault.
let impl_FaultRecord__part (self: t_FaultRecord) (part: u8) : t_FaultPart =
  let kinds:t_Array (Core_models.Option.t_Option t_FaultKind) (mk_usize 32) =
    Rust_primitives.Hax.repeat (Core_models.Option.Option_None
        <:
        Core_models.Option.t_Option t_FaultKind)
      (mk_usize 32)
  in
  let first:usize =
    Core_models.Num.impl_usize__saturating_mul (Core_models.Convert.f_from #usize
          #u8
          #FStar.Tactics.Typeclasses.solve
          part
        <:
        usize)
      v_FAULT_PART_TASKS
  in
  let kinds:t_Array (Core_models.Option.t_Option t_FaultKind) (mk_usize 32) =
    Rust_primitives.Hax.Folds.fold_range (mk_usize 0)
      v_FAULT_PART_TASKS
      (fun kinds temp_1_ ->
          let kinds:t_Array (Core_models.Option.t_Option t_FaultKind) (mk_usize 32) = kinds in
          let _:usize = temp_1_ in
          true)
      kinds
      (fun kinds offset ->
          let kinds:t_Array (Core_models.Option.t_Option t_FaultKind) (mk_usize 32) = kinds in
          let offset:usize = offset in
          match
            Core_models.Slice.impl__get #(Core_models.Option.t_Option t_FaultKind)
              #usize
              (self.f_faults <: t_Slice (Core_models.Option.t_Option t_FaultKind))
              (Core_models.Num.impl_usize__saturating_add first offset <: usize)
            <:
            Core_models.Option.t_Option (Core_models.Option.t_Option t_FaultKind)
          with
          | Core_models.Option.Option_Some fault ->
            let kinds:t_Array (Core_models.Option.t_Option t_FaultKind) (mk_usize 32) =
              Rust_primitives.Hax.Monomorphized_update_at.update_at_usize kinds offset fault
            in
            kinds
          | _ -> kinds)
  in
  { f_kinds = kinds } <: t_FaultPart

/// Writes part `index` into the record. The tasks of the part at or above the task capacity
/// are ignored.
let impl_FaultRecord__apply (self: t_FaultRecord) (index: u8) (part: t_FaultPart) : t_FaultRecord =
  let first:usize =
    Core_models.Num.impl_usize__saturating_mul (Core_models.Convert.f_from #usize
          #u8
          #FStar.Tactics.Typeclasses.solve
          index
        <:
        usize)
      v_FAULT_PART_TASKS
  in
  let v_end:usize = Core_models.Num.impl_usize__saturating_add first v_FAULT_PART_TASKS in
  let v_end:usize =
    if v_end >. Hs_sophron_task.Capacity.v_MAX_TASKS
    then
      let v_end:usize = Hs_sophron_task.Capacity.v_MAX_TASKS in
      v_end
    else v_end
  in
  let self:t_FaultRecord =
    Rust_primitives.Hax.Folds.fold_range first
      v_end
      (fun self temp_1_ ->
          let self:t_FaultRecord = self in
          let _:usize = temp_1_ in
          true)
      self
      (fun self task ->
          let self:t_FaultRecord = self in
          let task:usize = task in
          let self:t_FaultRecord =
            {
              self with
              f_faults
              =
              Rust_primitives.Hax.Monomorphized_update_at.update_at_usize self.f_faults
                task
                (part.f_kinds.[ task -! first <: usize ] <: Core_models.Option.t_Option t_FaultKind)
            }
            <:
            t_FaultRecord
          in
          self)
  in
  self

let impl_47: Core_models.Clone.t_Clone t_FaultPart =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_48': Core_models.Marker.t_Copy t_FaultPart

unfold
let impl_48 = impl_48'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_49': Core_models.Fmt.t_Debug t_FaultPart

unfold
let impl_49 = impl_49'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_50': Core_models.Marker.t_StructuralPartialEq t_FaultPart

unfold
let impl_50 = impl_50'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_51': Core_models.Cmp.t_PartialEq t_FaultPart t_FaultPart

unfold
let impl_51 = impl_51'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_52': Core_models.Cmp.t_Eq t_FaultPart

unfold
let impl_52 = impl_52'

/// A request that a receive returns (SPH-KRN-024). The payload bytes are in the inbox of the
/// receiver (SPH-KRN-002).
type t_Request = {
  f_sender:t_TaskId;
  f_op:u16;
  f_len:u16
}

let impl_53: Core_models.Clone.t_Clone t_Request =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_54': Core_models.Marker.t_Copy t_Request

unfold
let impl_54 = impl_54'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_55': Core_models.Fmt.t_Debug t_Request

unfold
let impl_55 = impl_55'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_56': Core_models.Marker.t_StructuralPartialEq t_Request

unfold
let impl_56 = impl_56'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_57': Core_models.Cmp.t_PartialEq t_Request t_Request

unfold
let impl_57 = impl_57'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_58': Core_models.Cmp.t_Eq t_Request

unfold
let impl_58 = impl_58'

/// A system call.
type t_Syscall =
  | Syscall_Recv {
    f_mask:u32;
    f_accept_requests:bool
  }: t_Syscall
  | Syscall_Post {
    f_to:t_TaskIndex;
    f_bits:u32
  }: t_Syscall
  | Syscall_Send {
    f_to:t_TaskIndex;
    f_op:u16;
    f_len:u16;
    f_reply_capacity:u16
  }: t_Syscall
  | Syscall_Reply {
    f_to:t_TaskId;
    f_code:u16;
    f_len:u16
  }: t_Syscall
  | Syscall_SetTimer {
    f_deadline_us:u64;
    f_bits:u32
  }: t_Syscall
  | Syscall_ClearTimer : t_Syscall
  | Syscall_Now : t_Syscall
  | Syscall_UnmaskIrq { f_irq:u8 }: t_Syscall
  | Syscall_Panic : t_Syscall
  | Syscall_Restart { f_task:t_TaskIndex }: t_Syscall
  | Syscall_Faults { f_part:u8 }: t_Syscall
  | Syscall_ReportFault { f_task:t_TaskIndex }: t_Syscall
  | Syscall_TaskState { f_task:t_TaskIndex }: t_Syscall
  | Syscall_DeviceId : t_Syscall
  | Syscall_SelfTest : t_Syscall

let impl_59: Core_models.Clone.t_Clone t_Syscall =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_60': Core_models.Marker.t_Copy t_Syscall

unfold
let impl_60 = impl_60'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_61': Core_models.Fmt.t_Debug t_Syscall

unfold
let impl_61 = impl_61'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_62': Core_models.Marker.t_StructuralPartialEq t_Syscall

unfold
let impl_62 = impl_62'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_63': Core_models.Cmp.t_PartialEq t_Syscall t_Syscall

unfold
let impl_63 = impl_63'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_64': Core_models.Cmp.t_Eq t_Syscall

unfold
let impl_64 = impl_64'

/// The result of a system call.
type t_SyscallReturn =
  | SyscallReturn_Done : t_SyscallReturn
  | SyscallReturn_Notified : u32 -> t_SyscallReturn
  | SyscallReturn_Request : t_Request -> t_SyscallReturn
  | SyscallReturn_Reply {
    f_code:u16;
    f_len:u16
  }: t_SyscallReturn
  | SyscallReturn_ReceiverFailed : t_SyscallReturn
  | SyscallReturn_ReplyDiscarded : t_SyscallReturn
  | SyscallReturn_Now : u64 -> t_SyscallReturn
  | SyscallReturn_Faults : t_FaultPart -> t_SyscallReturn
  | SyscallReturn_TaskState : t_TaskStatus -> t_SyscallReturn
  | SyscallReturn_DeviceId : Core_models.Option.t_Option t_DeviceId -> t_SyscallReturn
  | SyscallReturn_SelfTest : t_StepResult -> t_SyscallReturn
  | SyscallReturn_SelfTestGranted : t_SyscallReturn

let impl_65: Core_models.Clone.t_Clone t_SyscallReturn =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_66': Core_models.Marker.t_Copy t_SyscallReturn

unfold
let impl_66 = impl_66'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_67': Core_models.Fmt.t_Debug t_SyscallReturn

unfold
let impl_67 = impl_67'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_68': Core_models.Marker.t_StructuralPartialEq t_SyscallReturn

unfold
let impl_68 = impl_68'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_69': Core_models.Cmp.t_PartialEq t_SyscallReturn t_SyscallReturn

unfold
let impl_69 = impl_69'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_70': Core_models.Cmp.t_Eq t_SyscallReturn

unfold
let impl_70 = impl_70'
