module Hs_sophron_cell.Seq
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

/// The result of one read attempt on a cell.
type t_Attempt =
  | Attempt_Value : u32 -> t_Attempt
  | Attempt_Overlap : t_Attempt
  | Attempt_Never : t_Attempt

/// Gives the odd sequence that a publish that finds `start` stores before it writes the words
/// (SPH-CELL-012).
/// An even `start` steps to the next odd value. An odd `start` is the sequence of a publish that
/// a stopped writer did not complete, so its words are not a complete value: the sequence stays
/// odd, and no read accepts the words until the publish of the restarted writer completes.
let begin_sequence (start: u32)
    : Prims.Pure u32
      Prims.l_True
      (ensures
        fun result ->
          let result:u32 = result in
          (result %! mk_u32 2 <: u32) =. mk_u32 1 &&
          (result /! mk_u32 2 <: u32) =. (start /! mk_u32 2 <: u32)) =
  if (start %! mk_u32 2 <: u32) =. mk_u32 1
  then start
  else Core_models.Num.impl_u32__wrapping_add start (mk_u32 1)

/// Tells whether `end` is the sequence after a publish that found `start` (SPH-CELL-011,
/// SPH-CELL-012). The F* proof of [`next_sequence`] states this:
/// - the sequence is even and not 0;
/// - the publish count, half the sequence, is one more than half of `start`, modulo 2^31;
/// - a count of 0 skips to 1.
let counts_one_more (start v_end: u32) : bool =
  let count:u32 =
    (Core_models.Num.impl_u32__wrapping_add (start /! mk_u32 2 <: u32) (mk_u32 1) <: u32) %!
    mk_u32 2147483648
  in
  let expected:u32 = if count =. mk_u32 0 then mk_u32 1 else count in
  (v_end %! mk_u32 2 <: u32) =. mk_u32 0 && v_end <>. mk_u32 0 &&
  (v_end /! mk_u32 2 <: u32) =. expected

/// Gives the even sequence after a publish that found `start` (SPH-CELL-011, SPH-CELL-012).
/// The publish count, half the sequence, is one more than the count of the last complete
/// publish, also when `start` is odd. The sequence wraps after 2^31 publishes. A wrap that
/// reaches zero skips to two, so that zero keeps the meaning \"no publish\".
let next_sequence (start: u32)
    : Prims.Pure u32
      Prims.l_True
      (ensures
        fun result ->
          let result:u32 = result in
          counts_one_more start result) =
  let v_end:u32 = Core_models.Num.impl_u32__wrapping_add (begin_sequence start <: u32) (mk_u32 1) in
  if v_end =. mk_u32 0 then mk_u32 2 else v_end

/// Tells whether `result` is the classification of a cell read that loaded `before` and `after`
/// (SPH-CELL-010). The F* proof of [`classify`] states this: the read gives `Never` exactly when
/// `before` is 0, and a value exactly when `before` is even, not 0 and equal to `after`. The value
/// is half the sequence.
let classifies (before after: u32) (result: t_Attempt) : bool =
  let stable:bool =
    (before %! mk_u32 2 <: u32) =. mk_u32 0 && before =. after && before <>. mk_u32 0
  in
  match result <: t_Attempt with
  | Attempt_Value count -> stable && count =. (before /! mk_u32 2 <: u32)
  | _ ->
    match result <: t_Attempt with
    | Attempt_Never  -> before =. mk_u32 0
    | _ -> before <>. mk_u32 0 && ~.stable

/// Classifies a cell read from the sequence before and after the words were read
/// (SPH-CELL-010).
let classify (before after: u32)
    : Prims.Pure t_Attempt
      Prims.l_True
      (ensures
        fun result ->
          let result:t_Attempt = result in
          classifies before after result) =
  if before =. mk_u32 0
  then Attempt_Never <: t_Attempt
  else
    let in_progress:bool = (before %! mk_u32 2 <: u32) =. mk_u32 1 in
    let changed:bool = before <>. after in
    if in_progress || changed
    then Attempt_Overlap <: t_Attempt
    else Attempt_Value (before >>! mk_i32 1) <: t_Attempt

/// Gives the sequence of a ring slot that holds push number `push_number`, when the push is
/// complete. The sequence is even.
let complete_sequence (push_number: usize)
    : Prims.Pure usize
      Prims.l_True
      (ensures
        fun result ->
          let result:usize = result in
          (result %! mk_usize 2 <: usize) =. mk_usize 0) =
  Core_models.Num.impl_usize__wrapping_add (Core_models.Num.impl_usize__wrapping_mul push_number
        (mk_usize 2)
      <:
      usize)
    (mk_usize 2)

/// Gives the odd sequence that push number `push_number` stores into its slot before it writes the
/// words (SPH-CELL-022, SPH-CELL-023).
/// The sequence depends only on the push number, not on the content of the slot. A writer that
/// stopped during a push did not change the push count, so its restarted run stores the same odd
/// sequence into the same slot. The sequence is not the complete sequence of any push number, so
/// no read accepts the slot until the push completes.
let begin_push_sequence (push_number: usize)
    : Prims.Pure usize
      Prims.l_True
      (ensures
        fun result ->
          let result:usize = result in
          b2t ((result %! mk_usize 2 <: usize) =. mk_usize 1 <: bool) /\
          (forall (cursor: usize). b2t (result <>. (complete_sequence cursor <: usize) <: bool))) =
  Core_models.Num.impl_usize__wrapping_sub (complete_sequence push_number <: usize) (mk_usize 1)

/// Tells whether a ring slot read is complete: the slot held the expected push before and after
/// the words were read (SPH-CELL-022).
let slot_read_complete (before after expected: usize) : bool =
  let started_complete:bool = before =. expected in
  let ended_complete:bool = after =. expected in
  started_complete && ended_complete

/// The next read of a ring reader.
type t_Position =
  | Position_Empty : t_Position
  | Position_Slot {
    f_cursor:usize;
    f_lost:usize
  }: t_Position

/// Tells whether `lost` is the number of pushes beyond `capacity` in a distance of `behind` pushes
/// (SPH-CELL-021). The F* proof of [`overwritten`] states this.
let counts_only_beyond_capacity (behind capacity lost: usize) : bool =
  if behind >. capacity
  then lost =. (Core_models.Num.impl_usize__wrapping_sub behind capacity <: usize)
  else lost =. mk_usize 0

/// Gives the number of pushes that a reader `behind` pushes back has lost in a ring of
/// `capacity` slots (SPH-CELL-021).
let overwritten (behind capacity: usize)
    : Prims.Pure usize
      Prims.l_True
      (ensures
        fun result ->
          let result:usize = result in
          counts_only_beyond_capacity behind capacity result) =
  Core_models.Num.impl_usize__saturating_sub behind capacity

/// Tells whether `result` is the correct next read of a reader at push number `cursor` with `lost`
/// lost values, after `pushed` pushes into a ring of `capacity` slots (SPH-CELL-021). The F* proof
/// of [`position`] states this:
/// - the read is empty exactly when the reader has read each push;
/// - else the next push number is at most `capacity` pushes back, and not after the last push;
/// - a reader at most `capacity` pushes back skips no push and counts no loss;
/// - the count of lost values grows by the number of pushes skipped, and saturates.
let position_is_correct (pushed cursor lost capacity: usize) (result: t_Position) : bool =
  let behind:usize = Core_models.Num.impl_usize__wrapping_sub pushed cursor in
  match result <: t_Position with
  | Position_Slot { f_cursor = next ; f_lost = counted } ->
    let skipped:usize = Core_models.Num.impl_usize__wrapping_sub next cursor in
    let ahead:usize = Core_models.Num.impl_usize__wrapping_sub pushed next in
    let within:bool = behind <>. mk_usize 0 && ahead <>. mk_usize 0 && ahead <=. capacity in
    let no_false_loss:bool = behind >. capacity || skipped =. mk_usize 0 in
    within && no_false_loss &&
    counted =. (Core_models.Num.impl_usize__saturating_add lost skipped <: usize)
  | _ -> behind =. mk_usize 0

/// Gives the next read of a reader at push number `cursor` with `lost` lost values, after
/// `pushed` pushes into a ring of `capacity` slots (SPH-CELL-021).
/// A reader more than `capacity` pushes back skips to the oldest push that the ring holds, and
/// counts each push that it skips as lost. Push numbers wrap, so the distance is a wrapping
/// difference. The ring gives a capacity of 2 or more (SPH-CELL-020).
let position (pushed cursor lost capacity: usize)
    : Prims.Pure t_Position
      (requires capacity >. mk_usize 0)
      (ensures
        fun result ->
          let result:t_Position = result in
          position_is_correct pushed cursor lost capacity result) =
  let behind:usize = Core_models.Num.impl_usize__wrapping_sub pushed cursor in
  if behind =. mk_usize 0
  then Position_Empty <: t_Position
  else
    let skipped:usize = overwritten behind capacity in
    Position_Slot
    ({
        f_cursor = Core_models.Num.impl_usize__wrapping_add cursor skipped;
        f_lost = Core_models.Num.impl_usize__saturating_add lost skipped
      })
    <:
    t_Position
