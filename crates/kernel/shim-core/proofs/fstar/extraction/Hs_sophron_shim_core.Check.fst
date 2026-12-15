module Hs_sophron_shim_core.Check
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

/// Tells whether each byte of a buffer of one byte or more is inside a region, and neither range
/// passes the end of the 32-bit address space (SPH-PROC-060). The sums are in `u64`, where no sum of
/// two `u32` values wraps.
let holds (region: Hs_sophron_table.Layout.t_RegionEntry) (buffer: Hs_sophron_task.Words.t_Span)
    : bool =
  let base:u64 =
    Core_models.Convert.f_from #u64
      #u32
      #FStar.Tactics.Typeclasses.solve
      region.Hs_sophron_table.Layout.f_base
  in
  let region_end:u64 =
    Core_models.Num.impl_u64__wrapping_add base
      (Core_models.Convert.f_from #u64
          #u32
          #FStar.Tactics.Typeclasses.solve
          region.Hs_sophron_table.Layout.f_size
        <:
        u64)
  in
  let addr:u64 =
    Core_models.Convert.f_from #u64
      #u32
      #FStar.Tactics.Typeclasses.solve
      buffer.Hs_sophron_task.Words.f_addr
  in
  let buffer_end:u64 =
    Core_models.Num.impl_u64__wrapping_add addr
      (Core_models.Convert.f_from #u64
          #u16
          #FStar.Tactics.Typeclasses.solve
          buffer.Hs_sophron_task.Words.f_len
        <:
        u64)
  in
  let limit:u64 =
    Core_models.Convert.f_from #u64
      #u32
      #FStar.Tactics.Typeclasses.solve
      Core_models.Num.impl_u32__MAX
  in
  addr >=. base && buffer_end <=. region_end && region_end <=. limit && buffer_end <=. limit

/// Tells whether a region holds every byte of a buffer. A buffer of zero bytes is held by every
/// region; a buffer or a region whose range wraps past the end of the address space holds nothing.
/// The function compares each start with the room above it, and does not call `checked_add`,
/// because the F\\* library of the hax pin gives no model of `checked_add` (SPH-PROC-060). After the
/// compare, no sum wraps.
let contains (region: Hs_sophron_table.Layout.t_RegionEntry) (buffer: Hs_sophron_task.Words.t_Span)
    : Prims.Pure bool
      Prims.l_True
      (ensures
        fun result ->
          let result:bool = result in
          result =.
          ((buffer.Hs_sophron_task.Words.f_len =. mk_u16 0 <: bool) || (holds region buffer <: bool))
      ) =
  if buffer.Hs_sophron_task.Words.f_len =. mk_u16 0
  then true
  else
    let len:u32 =
      Core_models.Convert.f_from #u32
        #u16
        #FStar.Tactics.Typeclasses.solve
        buffer.Hs_sophron_task.Words.f_len
    in
    let buffer_wraps:bool =
      buffer.Hs_sophron_task.Words.f_addr >.
      (Core_models.Num.impl_u32__wrapping_sub Core_models.Num.impl_u32__MAX len <: u32)
    in
    let region_wraps:bool =
      region.Hs_sophron_table.Layout.f_base >.
      (Core_models.Num.impl_u32__wrapping_sub Core_models.Num.impl_u32__MAX
          region.Hs_sophron_table.Layout.f_size
        <:
        u32)
    in
    if buffer_wraps || region_wraps
    then false
    else
      let buffer_end:u32 =
        Core_models.Num.impl_u32__wrapping_add buffer.Hs_sophron_task.Words.f_addr len
      in
      let region_end:u32 =
        Core_models.Num.impl_u32__wrapping_add region.Hs_sophron_table.Layout.f_base
          region.Hs_sophron_table.Layout.f_size
      in
      buffer.Hs_sophron_task.Words.f_addr >=. region.Hs_sophron_table.Layout.f_base &&
      buffer_end <=. region_end

/// Tells whether region `index` of `regions` grants the buffer (SPH-PROC-060): the region is in
/// the list, has each bit of `access`, does not have the shared attribute, and holds each byte of
/// the buffer.
let granted_at
      (regions: t_Slice Hs_sophron_table.Layout.t_RegionEntry)
      (buffer: Hs_sophron_task.Words.t_Span)
      (access: u32)
      (index: usize)
    : bool =
  match
    Core_models.Slice.impl__get #Hs_sophron_table.Layout.t_RegionEntry #usize regions index
    <:
    Core_models.Option.t_Option Hs_sophron_table.Layout.t_RegionEntry
  with
  | Core_models.Option.Option_Some region ->
    let shared:bool =
      (region.Hs_sophron_table.Layout.f_attributes &. Hs_sophron_table.Layout.v_REGION_SHARED <: u32
      ) <>.
      mk_u32 0
    in
    (region.Hs_sophron_table.Layout.f_attributes &. access <: u32) =. access && ~.shared &&
    holds region buffer
  | _ -> false

/// Tells whether one region of `regions` with all the `access` attribute bits holds the buffer. A
/// region shared with another bus initiator holds no buffer: a bus master can change it during the
/// copy of the kernel (SPH-SHIM-026).
/// The loop runs over an index and looks at each region, so that hax extracts it and F\\* proves the
/// check for a list of every length (SPH-PROC-060).
let in_regions
      (regions: t_Slice Hs_sophron_table.Layout.t_RegionEntry)
      (buffer: Hs_sophron_task.Words.t_Span)
      (access: u32)
    : Prims.Pure bool
      Prims.l_True
      (ensures
        fun result ->
          let result:bool = result in
          (b2t (buffer.Hs_sophron_task.Words.f_len =. mk_u16 0 <: bool) ==> b2t result) /\
          (b2t ((buffer.Hs_sophron_task.Words.f_len <>. mk_u16 0 <: bool) && result) ==>
            (exists (index: usize). b2t (granted_at regions buffer access index <: bool))) /\
          (b2t (~.result <: bool) ==>
            (forall (index: usize). b2t (~.(granted_at regions buffer access index <: bool) <: bool)
            ))) =
  if buffer.Hs_sophron_task.Words.f_len =. mk_u16 0
  then true
  else
    let found:bool = false in
    Rust_primitives.Hax.Folds.fold_range (mk_usize 0)
      (Core_models.Slice.impl__len #Hs_sophron_table.Layout.t_RegionEntry regions <: usize)
      (fun found index ->
          let found:bool = found in
          let index:usize = index in
          (b2t found ==> (exists (at: usize). b2t (granted_at regions buffer access at <: bool))) /\
          (b2t (~.found <: bool) ==>
            (forall (at: usize).
                b2t
                ((at >=. index <: bool) || (~.(granted_at regions buffer access at <: bool) <: bool)
                ))))
      found
      (fun found index ->
          let found:bool = found in
          let index:usize = index in
          match
            Core_models.Slice.impl__get #Hs_sophron_table.Layout.t_RegionEntry #usize regions index
            <:
            Core_models.Option.t_Option Hs_sophron_table.Layout.t_RegionEntry
          with
          | Core_models.Option.Option_Some region ->
            let shared:bool =
              (region.Hs_sophron_table.Layout.f_attributes &.
                Hs_sophron_table.Layout.v_REGION_SHARED
                <:
                u32) <>.
              mk_u32 0
            in
            let granted:bool =
              (region.Hs_sophron_table.Layout.f_attributes &. access <: u32) =. access && ~.shared
            in
            let found:bool = found || granted && contains region buffer in
            found
          | _ -> found)
