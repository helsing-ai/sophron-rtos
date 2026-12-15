module Hs_sophron_shim_core.Sources
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

/// One interrupt record of the image table, as the decisions of this module need it: its number,
/// and the line and the bit of the source when the number is a source.
type t_Record = {
  f_irq:u8;
  f_source:Core_models.Option.t_Option (u8 & u8)
}

/// What the shim core does on a trap of a divided line: the records whose events it gives the kernel
/// core, and the records that it holds.
type t_Delivery = {
  f_give:u32;
  f_held:u32
}

/// Gives the bit of record `index`, or 0 for an index not below the interrupt capacity.
let bit (index: usize) : u32 = Hs_sophron_task.Capacity.irq_bit index

/// Tells whether `record` is a source of line `line` whose bit `pending` holds. A source bit of 32
/// or more is not in `pending`.
/// The function compares the source bit with the width of `pending`, and does not call
/// `checked_shl`, because the F\* library of the hax pin gives no model of `checked_shl`
/// (SPH-PROC-060).
let raises (record: t_Record) (line: u8) (pending: u32) : bool =
  match record.f_source <: Core_models.Option.t_Option (u8 & u8) with
  | Core_models.Option.Option_Some (record_line, source) ->
    if record_line <>. line || source >=. mk_u8 32
    then false
    else ((mk_u32 1 <<! source <: u32) &. pending <: u32) <>. mk_u32 0
  | _ -> false

/// Tells whether record `index` of `records` is a raised source of line `line` (SPH-PROC-060).
let raised_at (records: t_Slice t_Record) (line: u8) (pending: u32) (index: usize) : bool =
  match
    Core_models.Slice.impl__get #t_Record #usize records index
    <:
    Core_models.Option.t_Option t_Record
  with
  | Core_models.Option.Option_Some record -> raises record line pending
  | _ -> false

/// Tells whether the masks `give` and `kept` obey the rules of [`delivered`] for record `index`,
/// when the loop has looked at the records below `done` (SPH-PROC-060).
let delivered_below
      (records: t_Slice t_Record)
      (line: u8)
      (pending masked held give kept: u32)
      (index done: usize)
    : bool =
  let given:bool = Hs_sophron_task.Capacity.irq_has_bit give index in
  let now_held:bool = Hs_sophron_task.Capacity.irq_has_bit kept index in
  let was_held:bool = Hs_sophron_task.Capacity.irq_has_bit held index in
  let raised:bool = index <. done && raised_at records line pending index in
  let v_new:bool = (given || now_held) && ~.was_held in
  let unmasked:bool = ~.(given && (Hs_sophron_task.Capacity.irq_has_bit masked index <: bool)) in
  let kept_held:bool = ~.was_held || now_held in
  let new_raised:bool = ~.v_new || raised in
  let one_of:bool = ~.(given && now_held && (~.was_held <: bool)) in
  unmasked && kept_held && new_raised && one_of

/// Tells whether the delivery obeys SPH-PROC-060 for record `index` (SPH-SHIM-048, SPH-SHIM-049):
/// the record is not given when it is masked; a record that was held stays held; a new record is
/// given or held only when it is a raised source of the line; and a new record is not both given
/// and held.
let delivered
      (records: t_Slice t_Record)
      (line: u8)
      (pending masked held: u32)
      (result: t_Delivery)
      (index: usize)
    : bool =
  delivered_below records
    line
    pending
    masked
    held
    result.f_give
    result.f_held
    index
    (Core_models.Slice.impl__len #t_Record records <: usize)

/// Decides the delivery of the pending sources `pending` of line `line` (SPH-SHIM-048,
/// SPH-SHIM-049). `masked` holds the masks of the last outcome and `held` the records that the shim
/// core holds. A pending source that no record names gives nothing. The result names records of the
/// image table and holds no bit of `pending`, so the notification bits of a doorbell post come from
/// the record of the receiving core and not from the sender (SPH-MC-015).
/// @relation(SPH-MC-015, SPH-SHIM-048, SPH-SHIM-049, scope=function, role=Implements)
/// The loop runs over an index, so that hax extracts it and F\\* proves the delivery for a list of
/// records of every length (SPH-PROC-060).
let deliver (records: t_Slice t_Record) (line: u8) (pending masked held: u32)
    : Prims.Pure t_Delivery
      Prims.l_True
      (ensures
        fun result ->
          let result:t_Delivery = result in
          forall (index: usize).
            b2t (index <. Hs_sophron_task.Capacity.v_MAX_INTERRUPTS <: bool) ==>
            b2t (delivered records line pending masked held result index <: bool)) =
  let give:u32 = mk_u32 0 in
  let kept:u32 = held in
  let (give: u32), (kept: u32) =
    Rust_primitives.Hax.Folds.fold_range (mk_usize 0)
      (Core_models.Slice.impl__len #t_Record records <: usize)
      (fun temp_0_ index ->
          let (give: u32), (kept: u32) = temp_0_ in
          let index:usize = index in
          forall (at: usize).
            b2t (at <. Hs_sophron_task.Capacity.v_MAX_INTERRUPTS <: bool) ==>
            b2t (delivered_below records line pending masked held give kept at index <: bool))
      (give, kept <: (u32 & u32))
      (fun temp_0_ index ->
          let (give: u32), (kept: u32) = temp_0_ in
          let index:usize = index in
          match
            Core_models.Slice.impl__get #t_Record #usize records index
            <:
            Core_models.Option.t_Option t_Record
          with
          | Core_models.Option.Option_Some record ->
            if ~.(raises record line pending <: bool) <: bool
            then give, kept <: (u32 & u32)
            else
              if (masked &. (bit index <: u32) <: u32) <>. mk_u32 0 <: bool
              then
                let kept:u32 = kept |. (bit index <: u32) in
                give, kept <: (u32 & u32)
              else
                let give:u32 = give |. (bit index <: u32) in
                give, kept <: (u32 & u32)
          | _ -> give, kept <: (u32 & u32))
  in
  { f_give = give; f_held = kept } <: t_Delivery
