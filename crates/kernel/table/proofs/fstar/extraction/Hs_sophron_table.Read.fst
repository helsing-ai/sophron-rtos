module Hs_sophron_table.Read
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

/// A structural defect of the table bytes.
type t_ParseError =
  | ParseError_TooShort : t_ParseError
  | ParseError_TooLong : t_ParseError
  | ParseError_BadMagic : t_ParseError
  | ParseError_BadVersion : t_ParseError
  | ParseError_BadBand : t_ParseError
  | ParseError_BadRegionRange : t_ParseError
  | ParseError_BadGrant : t_ParseError
  | ParseError_BadFlags : t_ParseError

let t_ParseError_cast_to_repr (x: t_ParseError) : isize =
  match x <: t_ParseError with
  | ParseError_TooShort  -> mk_isize 0
  | ParseError_TooLong  -> mk_isize 1
  | ParseError_BadMagic  -> mk_isize 2
  | ParseError_BadVersion  -> mk_isize 3
  | ParseError_BadBand  -> mk_isize 4
  | ParseError_BadRegionRange  -> mk_isize 5
  | ParseError_BadGrant  -> mk_isize 6
  | ParseError_BadFlags  -> mk_isize 7

let impl_2: Core_models.Clone.t_Clone t_ParseError =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_3': Core_models.Marker.t_Copy t_ParseError

unfold
let impl_3 = impl_3'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_4': Core_models.Fmt.t_Debug t_ParseError

unfold
let impl_4 = impl_4'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_5': Core_models.Marker.t_StructuralPartialEq t_ParseError

unfold
let impl_5 = impl_5'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_6': Core_models.Cmp.t_PartialEq t_ParseError t_ParseError

unfold
let impl_6 = impl_6'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_7': Core_models.Cmp.t_Eq t_ParseError

unfold
let impl_7 = impl_7'

/// A table whose length, magic, version and records are valid.
type t_Table = {
  f_bytes:t_Slice u8;
  f_header:Hs_sophron_table.Layout.t_TableHeader
}

let impl_8: Core_models.Clone.t_Clone t_Table =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_9': Core_models.Marker.t_Copy t_Table

unfold
let impl_9 = impl_9'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_10': Core_models.Fmt.t_Debug t_Table

unfold
let impl_10 = impl_10'

/// Gives the header.
let impl__header (self: t_Table) : Hs_sophron_table.Layout.t_TableHeader = self.f_header

/// Gives the bytes that the CRC of the table covers: each byte before the CRC field
/// (SPH-BLD-049).
let impl__crc_covered (self: t_Table) : t_Slice u8 =
  let v_end:usize =
    Core_models.Num.impl_usize__saturating_sub (Core_models.Slice.impl__len #u8 self.f_bytes
        <:
        usize)
      Hs_sophron_table.Layout.v_TABLE_CRC_LEN
  in
  Core_models.Option.impl__unwrap_or #(t_Slice u8)
    (Core_models.Slice.impl__get #u8
        #(Core_models.Ops.Range.t_RangeTo usize)
        self.f_bytes
        ({ Core_models.Ops.Range.f_end = v_end } <: Core_models.Ops.Range.t_RangeTo usize)
      <:
      Core_models.Option.t_Option (t_Slice u8))
    ((let list:Prims.list u8 = [] in
        FStar.Pervasives.assert_norm (Prims.eq2 (List.Tot.length list) 0);
        Rust_primitives.Hax.array_of_list 0 list)
      <:
      t_Slice u8)

/// Tells whether no defect is found.
/// A match, not `Option::is_none`, because the F\* library of the hax pin states `is_none` only in
/// one direction, and the proof of [`Table::parse`] needs both (SPH-PROC-051).
let is_clear (defect: Core_models.Option.t_Option t_ParseError) : bool =
  match defect <: Core_models.Option.t_Option t_ParseError with
  | Core_models.Option.Option_None  -> true
  | _ -> false

/// Tells whether a record is found, for the same reason as [`is_clear`] (SPH-PROC-051).
let found (#v_T: Type0) (record: Core_models.Option.t_Option v_T) : bool =
  match record <: Core_models.Option.t_Option v_T with
  | Core_models.Option.Option_Some _ -> true
  | _ -> false

/// Tells whether `length` bytes from `offset` are inside `bytes` (SPH-PROC-051).
let fits (bytes: t_Slice u8) (offset length: usize) : bool =
  offset <=. (Core_models.Slice.impl__len #u8 bytes <: usize) &&
  (Core_models.Num.impl_usize__wrapping_sub (Core_models.Slice.impl__len #u8 bytes <: usize) offset
    <:
    usize) >=.
  length

/// Tells whether the length of the table bytes is the length that its counts need
/// (SPH-PROC-051).
let has_its_length (table: t_Table) : bool =
  let header:Hs_sophron_table.Layout.t_TableHeader = table.f_header in
  (Core_models.Slice.impl__len #u8 table.f_bytes <: usize) =.
  (Hs_sophron_table.Layout.table_len header.Hs_sophron_table.Layout.f_task_count
      header.Hs_sophron_table.Layout.f_irq_count
      header.Hs_sophron_table.Layout.f_region_count
    <:
    usize)

/// Tells whether an accessor obeys its rule (SPH-PROC-051): no record at an index not below the
/// count, and for a table with the length that its counts need, a record at each index below it.
let record_agrees (table: t_Table) (found: bool) (index count: u8) : bool =
  if index >=. count then ~.found else ~.(has_its_length table <: bool) || found

let read_u8 (bytes: t_Slice u8) (offset: usize)
    : Prims.Pure (Core_models.Option.t_Option u8)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option u8 = result in
          (found #u8 result <: bool) =.
          (offset <. (Core_models.Slice.impl__len #u8 bytes <: usize) <: bool)) =
  match Core_models.Slice.impl__get #u8 #usize bytes offset <: Core_models.Option.t_Option u8 with
  | Core_models.Option.Option_Some byte ->
    Core_models.Option.Option_Some byte <: Core_models.Option.t_Option u8
  | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option u8

let read_array (v_N: usize) (bytes: t_Slice u8) (offset: usize)
    : Prims.Pure (Core_models.Option.t_Option (t_Array u8 v_N))
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option (t_Array u8 v_N) = result in
          (found #(t_Array u8 v_N) result <: bool) =. (fits bytes offset v_N <: bool)) =
  let v_end:usize = Core_models.Num.impl_usize__saturating_add offset v_N in
  match
    Core_models.Slice.impl__get #u8
      #(Core_models.Ops.Range.t_Range usize)
      bytes
      ({ Core_models.Ops.Range.f_start = offset; Core_models.Ops.Range.f_end = v_end }
        <:
        Core_models.Ops.Range.t_Range usize)
    <:
    Core_models.Option.t_Option (t_Slice u8)
  with
  | Core_models.Option.Option_Some slice ->
    (match
        Core_models.Convert.f_try_from #(t_Array u8 v_N)
          #(t_Slice u8)
          #FStar.Tactics.Typeclasses.solve
          slice
        <:
        Core_models.Result.t_Result (t_Array u8 v_N) Core_models.Array.t_TryFromSliceError
      with
      | Core_models.Result.Result_Ok array ->
        Core_models.Option.Option_Some array <: Core_models.Option.t_Option (t_Array u8 v_N)
      | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option (t_Array u8 v_N))
  | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option (t_Array u8 v_N)

let read_u16 (bytes: t_Slice u8) (offset: usize)
    : Prims.Pure (Core_models.Option.t_Option u16)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option u16 = result in
          (found #u16 result <: bool) =. (fits bytes offset (mk_usize 2) <: bool)) =
  match
    read_array (mk_usize 2) bytes offset <: Core_models.Option.t_Option (t_Array u8 (mk_usize 2))
  with
  | Core_models.Option.Option_Some array ->
    Core_models.Option.Option_Some (Core_models.Num.impl_u16__from_le_bytes array)
    <:
    Core_models.Option.t_Option u16
  | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option u16

let read_u32 (bytes: t_Slice u8) (offset: usize)
    : Prims.Pure (Core_models.Option.t_Option u32)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option u32 = result in
          (found #u32 result <: bool) =. (fits bytes offset (mk_usize 4) <: bool)) =
  match
    read_array (mk_usize 4) bytes offset <: Core_models.Option.t_Option (t_Array u8 (mk_usize 4))
  with
  | Core_models.Option.Option_Some array ->
    Core_models.Option.Option_Some (Core_models.Num.impl_u32__from_le_bytes array)
    <:
    Core_models.Option.t_Option u32
  | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option u32

/// Gives the CRC of the table, the last field of the table (SPH-BLD-049).
let impl__crc (self: t_Table) : Core_models.Option.t_Option u32 =
  read_u32 self.f_bytes
    (Core_models.Num.impl_usize__saturating_sub (Core_models.Slice.impl__len #u8 self.f_bytes
          <:
          usize)
        Hs_sophron_table.Layout.v_TABLE_CRC_LEN
      <:
      usize)

/// Tells whether the grants word of task record `index` holds only known grants.
let impl__grants_valid (self: t_Table) (index: u8) : bool =
  let offset:usize =
    Core_models.Num.impl_usize__saturating_add (Core_models.Num.impl_usize__saturating_add Hs_sophron_table.Layout.v_HEADER_LEN
          (Core_models.Num.impl_usize__wrapping_mul (Core_models.Convert.f_from #usize
                  #u8
                  #FStar.Tactics.Typeclasses.solve
                  index
                <:
                usize)
              Hs_sophron_table.Layout.v_TASK_LEN
            <:
            usize)
        <:
        usize)
      Hs_sophron_table.Layout.v_GRANTS_OFFSET
  in
  let known:u32 =
    Core_models.Convert.f_from #u32
      #u8
      #FStar.Tactics.Typeclasses.solve
      ((Hs_sophron_table.Layout.v_GRANT_FAULT_REPORT |. Hs_sophron_table.Layout.v_GRANT_TASK_STATE
          <:
          u8) |.
        Hs_sophron_table.Layout.v_GRANT_SELF_TEST
        <:
        u8)
  in
  match read_u32 self.f_bytes offset <: Core_models.Option.t_Option u32 with
  | Core_models.Option.Option_Some word -> (word &. (~.known <: u32) <: u32) =. mk_u32 0
  | _ -> false

/// Tells whether the flags word of the header holds only known flags (SPH-PROC-051).
let flags_valid (bytes: t_Slice u8) : bool =
  let known:u32 = Hs_sophron_table.Layout.v_FLAGS_WORD_KNOWN in
  ((Core_models.Option.impl__unwrap_or #u32
        (read_u32 bytes Hs_sophron_table.Layout.v_FLAGS_OFFSET <: Core_models.Option.t_Option u32)
        (mk_u32 0)
      <:
      u32) &.
    (~.known <: u32)
    <:
    u32) =.
  mk_u32 0

/// Tells whether a parse result is a table of the given bytes, with the length that its counts
/// need and known flags (SPH-PROC-051). An error satisfies it.
let parse_obeys_the_layout
      (bytes: t_Slice u8)
      (result: Core_models.Result.t_Result t_Table t_ParseError)
    : bool =
  match result <: Core_models.Result.t_Result t_Table t_ParseError with
  | Core_models.Result.Result_Ok table ->
    table.f_bytes =. bytes && has_its_length table && flags_valid bytes
  | _ -> true

/// Reads the fixed-size fields of a record: eight bytes and four words at the given offsets.
type t_Fields = {
  f_bytes:t_Slice u8;
  f_base:usize
}

let impl_1__byte (self: t_Fields) (relative: usize) : Core_models.Option.t_Option u8 =
  read_u8 self.f_bytes (Core_models.Num.impl_usize__saturating_add self.f_base relative <: usize)

let impl_1__word (self: t_Fields) (relative: usize) : Core_models.Option.t_Option u32 =
  read_u32 self.f_bytes (Core_models.Num.impl_usize__saturating_add self.f_base relative <: usize)

/// Gives the kernel image record (SPH-BLD-049).
let impl__kernel_image (self: t_Table)
    : Core_models.Option.t_Option Hs_sophron_table.Layout.t_KernelImage =
  let header:Hs_sophron_table.Layout.t_TableHeader = self.f_header in
  let offset:usize =
    Hs_sophron_table.Layout.records_len header.Hs_sophron_table.Layout.f_task_count
      header.Hs_sophron_table.Layout.f_irq_count
      header.Hs_sophron_table.Layout.f_region_count
  in
  let fields:t_Fields = { f_bytes = self.f_bytes; f_base = offset } <: t_Fields in
  match
    impl_1__word fields Hs_sophron_table.Layout.v_KERNEL_START_OFFSET,
    impl_1__word fields Hs_sophron_table.Layout.v_KERNEL_LENGTH_OFFSET,
    impl_1__word fields Hs_sophron_table.Layout.v_KERNEL_CRC_OFFSET
    <:
    (Core_models.Option.t_Option u32 & Core_models.Option.t_Option u32 &
      Core_models.Option.t_Option u32)
  with
  | Core_models.Option.Option_Some start,
  Core_models.Option.Option_Some length,
  Core_models.Option.Option_Some crc ->
    Core_models.Option.Option_Some
    ({
        Hs_sophron_table.Layout.f_start = start;
        Hs_sophron_table.Layout.f_length = length;
        Hs_sophron_table.Layout.f_crc = crc
      }
      <:
      Hs_sophron_table.Layout.t_KernelImage)
    <:
    Core_models.Option.t_Option Hs_sophron_table.Layout.t_KernelImage
  | _ ->
    Core_models.Option.Option_None
    <:
    Core_models.Option.t_Option Hs_sophron_table.Layout.t_KernelImage

/// Gives the image record of task `index`, or `None` when the index is not below the task count
/// (SPH-BLD-049).
let impl__task_image (self: t_Table) (index: u8)
    : Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskImage =
  let header:Hs_sophron_table.Layout.t_TableHeader = self.f_header in
  if index >=. header.Hs_sophron_table.Layout.f_task_count
  then
    Core_models.Option.Option_None
    <:
    Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskImage
  else
    let offset:usize =
      Core_models.Num.impl_usize__saturating_add (Core_models.Num.impl_usize__saturating_add (Hs_sophron_table.Layout.records_len
                header.Hs_sophron_table.Layout.f_task_count
                header.Hs_sophron_table.Layout.f_irq_count
                header.Hs_sophron_table.Layout.f_region_count
              <:
              usize)
            Hs_sophron_table.Layout.v_KERNEL_IMAGE_LEN
          <:
          usize)
        (Core_models.Num.impl_usize__wrapping_mul (Core_models.Convert.f_from #usize
                #u8
                #FStar.Tactics.Typeclasses.solve
                index
              <:
              usize)
            Hs_sophron_table.Layout.v_TASK_IMAGE_LEN
          <:
          usize)
    in
    let fields:t_Fields = { f_bytes = self.f_bytes; f_base = offset } <: t_Fields in
    match
      impl_1__word fields Hs_sophron_table.Layout.v_TASK_IMAGE_LENGTH_OFFSET,
      impl_1__word fields Hs_sophron_table.Layout.v_TASK_IMAGE_CRC_OFFSET
      <:
      (Core_models.Option.t_Option u32 & Core_models.Option.t_Option u32)
    with
    | Core_models.Option.Option_Some length, Core_models.Option.Option_Some crc ->
      Core_models.Option.Option_Some
      ({ Hs_sophron_table.Layout.f_length = length; Hs_sophron_table.Layout.f_crc = crc }
        <:
        Hs_sophron_table.Layout.t_TaskImage)
      <:
      Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskImage
    | _ ->
      Core_models.Option.Option_None
      <:
      Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskImage

let impl_1__mask (self: t_Fields) (relative: usize) : Core_models.Option.t_Option u32 =
  match
    read_array (mk_usize 4)
      self.f_bytes
      (Core_models.Num.impl_usize__saturating_add self.f_base relative <: usize)
    <:
    Core_models.Option.t_Option (t_Array u8 (mk_usize 4))
  with
  | Core_models.Option.Option_Some array ->
    Core_models.Option.Option_Some (Core_models.Num.impl_u32__from_le_bytes array)
    <:
    Core_models.Option.t_Option u32
  | _ -> Core_models.Option.Option_None <: Core_models.Option.t_Option u32

let read_header (bytes: t_Slice u8)
    : Core_models.Option.t_Option Hs_sophron_table.Layout.t_TableHeader =
  let fields:t_Fields = { f_bytes = bytes; f_base = mk_usize 0 } <: t_Fields in
  match
    impl_1__word fields Hs_sophron_table.Layout.v_FAULT_BITS_OFFSET,
    impl_1__byte fields Hs_sophron_table.Layout.v_FLAGS_OFFSET,
    impl_1__byte fields Hs_sophron_table.Layout.v_CORE_OFFSET,
    impl_1__byte fields Hs_sophron_table.Layout.v_TASK_CAPACITY_OFFSET,
    impl_1__byte fields Hs_sophron_table.Layout.v_INTERRUPT_CAPACITY_OFFSET
    <:
    (Core_models.Option.t_Option u32 & Core_models.Option.t_Option u8 &
      Core_models.Option.t_Option u8 &
      Core_models.Option.t_Option u8 &
      Core_models.Option.t_Option u8)
  with
  | Core_models.Option.Option_Some fault_bits,
  Core_models.Option.Option_Some flags,
  Core_models.Option.Option_Some core,
  Core_models.Option.Option_Some task_capacity,
  Core_models.Option.Option_Some interrupt_capacity ->
    let task_count:Core_models.Option.t_Option u8 =
      impl_1__byte fields Hs_sophron_table.Layout.v_TASK_COUNT_OFFSET
    in
    let irq_count:Core_models.Option.t_Option u8 =
      impl_1__byte fields Hs_sophron_table.Layout.v_IRQ_COUNT_OFFSET
    in
    let region_count:Core_models.Option.t_Option u8 =
      impl_1__byte fields Hs_sophron_table.Layout.v_REGION_COUNT_OFFSET
    in
    let region_limit:Core_models.Option.t_Option u8 =
      impl_1__byte fields Hs_sophron_table.Layout.v_REGION_LIMIT_OFFSET
    in
    let mpu_flags:Core_models.Option.t_Option u8 =
      impl_1__byte fields Hs_sophron_table.Layout.v_MPU_FLAGS_OFFSET
    in
    let supervisor:Core_models.Option.t_Option u8 =
      impl_1__byte fields Hs_sophron_table.Layout.v_SUPERVISOR_OFFSET
    in
    (match
        task_count, irq_count, region_count, region_limit, mpu_flags, supervisor
        <:
        (Core_models.Option.t_Option u8 & Core_models.Option.t_Option u8 &
          Core_models.Option.t_Option u8 &
          Core_models.Option.t_Option u8 &
          Core_models.Option.t_Option u8 &
          Core_models.Option.t_Option u8)
      with
      | Core_models.Option.Option_Some task_count,
      Core_models.Option.Option_Some irq_count,
      Core_models.Option.Option_Some region_count,
      Core_models.Option.Option_Some region_limit,
      Core_models.Option.Option_Some mpu_flags,
      Core_models.Option.Option_Some supervisor ->
        Core_models.Option.Option_Some
        ({
            Hs_sophron_table.Layout.f_task_count = task_count;
            Hs_sophron_table.Layout.f_irq_count = irq_count;
            Hs_sophron_table.Layout.f_region_count = region_count;
            Hs_sophron_table.Layout.f_region_limit = region_limit;
            Hs_sophron_table.Layout.f_mpu_flags = mpu_flags;
            Hs_sophron_table.Layout.f_supervisor = supervisor;
            Hs_sophron_table.Layout.f_fault_bits = fault_bits;
            Hs_sophron_table.Layout.f_debug_image
            =
            (flags &. Hs_sophron_table.Layout.v_FLAG_DEBUG_IMAGE <: u8) <>. mk_u8 0;
            Hs_sophron_table.Layout.f_core = core;
            Hs_sophron_table.Layout.f_task_capacity = task_capacity;
            Hs_sophron_table.Layout.f_interrupt_capacity = interrupt_capacity
          }
          <:
          Hs_sophron_table.Layout.t_TableHeader)
        <:
        Core_models.Option.t_Option Hs_sophron_table.Layout.t_TableHeader
      | _ ->
        Core_models.Option.Option_None
        <:
        Core_models.Option.t_Option Hs_sophron_table.Layout.t_TableHeader)
  | _ ->
    Core_models.Option.Option_None
    <:
    Core_models.Option.t_Option Hs_sophron_table.Layout.t_TableHeader

let read_task (bytes: t_Slice u8) (offset: usize)
    : Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry =
  match
    read_array (mk_usize 16)
      bytes
      (Core_models.Num.impl_usize__saturating_add offset Hs_sophron_table.Layout.v_NAME_OFFSET
        <:
        usize)
    <:
    Core_models.Option.t_Option (t_Array u8 (mk_usize 16))
  with
  | Core_models.Option.Option_Some name ->
    let fields:t_Fields = { f_bytes = bytes; f_base = offset } <: t_Fields in
    (match
        impl_1__byte fields Hs_sophron_table.Layout.v_BAND_OFFSET <: Core_models.Option.t_Option u8
      with
      | Core_models.Option.Option_Some band ->
        (match
            Hs_sophron_table.Layout.impl_Band__from_byte band
            <:
            Core_models.Option.t_Option Hs_sophron_table.Layout.t_Band
          with
          | Core_models.Option.Option_Some band ->
            (match
                impl_1__byte fields Hs_sophron_table.Layout.v_PRIORITY_OFFSET,
                impl_1__byte fields Hs_sophron_table.Layout.v_FIRST_REGION_OFFSET,
                impl_1__byte fields Hs_sophron_table.Layout.v_TASK_REGION_COUNT_OFFSET,
                impl_1__word fields Hs_sophron_table.Layout.v_RESTART_OFFSET
                <:
                (Core_models.Option.t_Option u8 & Core_models.Option.t_Option u8 &
                  Core_models.Option.t_Option u8 &
                  Core_models.Option.t_Option u32)
              with
              | Core_models.Option.Option_Some priority,
              Core_models.Option.Option_Some first_region,
              Core_models.Option.Option_Some region_count,
              Core_models.Option.Option_Some restart ->
                (match
                    impl_1__byte fields Hs_sophron_table.Layout.v_RESTART_OFFSET
                    <:
                    Core_models.Option.t_Option u8
                  with
                  | Core_models.Option.Option_Some restart_times ->
                    let restart_window_s:u32 = restart >>! Core_models.Num.impl_u8__BITS in
                    (match
                        impl_1__word fields Hs_sophron_table.Layout.v_BUDGET_OFFSET,
                        impl_1__word fields Hs_sophron_table.Layout.v_STACK_OFFSET,
                        impl_1__mask fields Hs_sophron_table.Layout.v_SEND_MASK_OFFSET,
                        impl_1__mask fields Hs_sophron_table.Layout.v_POST_MASK_OFFSET
                        <:
                        (Core_models.Option.t_Option u32 & Core_models.Option.t_Option u32 &
                          Core_models.Option.t_Option u32 &
                          Core_models.Option.t_Option u32)
                      with
                      | Core_models.Option.Option_Some budget_us,
                      Core_models.Option.Option_Some stack_bytes,
                      Core_models.Option.Option_Some send_mask,
                      Core_models.Option.Option_Some post_mask ->
                        (match
                            impl_1__word fields Hs_sophron_table.Layout.v_PERIOD_OFFSET,
                            impl_1__word fields Hs_sophron_table.Layout.v_PERIOD_BUDGET_OFFSET,
                            impl_1__byte fields Hs_sophron_table.Layout.v_GRANTS_OFFSET
                            <:
                            (Core_models.Option.t_Option u32 & Core_models.Option.t_Option u32 &
                              Core_models.Option.t_Option u8)
                          with
                          | Core_models.Option.Option_Some period_us,
                          Core_models.Option.Option_Some period_budget_us,
                          Core_models.Option.Option_Some grants ->
                            Core_models.Option.Option_Some
                            ({
                                Hs_sophron_table.Layout.f_name = name;
                                Hs_sophron_table.Layout.f_band = band;
                                Hs_sophron_table.Layout.f_priority = priority;
                                Hs_sophron_table.Layout.f_first_region = first_region;
                                Hs_sophron_table.Layout.f_region_count = region_count;
                                Hs_sophron_table.Layout.f_restart_times = restart_times;
                                Hs_sophron_table.Layout.f_restart_window_s = restart_window_s;
                                Hs_sophron_table.Layout.f_budget_us = budget_us;
                                Hs_sophron_table.Layout.f_stack_bytes = stack_bytes;
                                Hs_sophron_table.Layout.f_send_mask = send_mask;
                                Hs_sophron_table.Layout.f_post_mask = post_mask;
                                Hs_sophron_table.Layout.f_period_us = period_us;
                                Hs_sophron_table.Layout.f_period_budget_us = period_budget_us;
                                Hs_sophron_table.Layout.f_grants = grants
                              }
                              <:
                              Hs_sophron_table.Layout.t_TaskEntry)
                            <:
                            Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry
                          | _ ->
                            Core_models.Option.Option_None
                            <:
                            Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry)
                      | _ ->
                        Core_models.Option.Option_None
                        <:
                        Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry)
                  | _ ->
                    Core_models.Option.Option_None
                    <:
                    Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry)
              | _ ->
                Core_models.Option.Option_None
                <:
                Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry)
          | _ ->
            Core_models.Option.Option_None
            <:
            Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry)
      | _ ->
        Core_models.Option.Option_None
        <:
        Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry)
  | _ ->
    Core_models.Option.Option_None
    <:
    Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry

/// Gives task record `index` of `table` for [`Table::task`]. The record accessors are outside the
/// impl block, because hax reads no contract of a method of an impl block with a lifetime
/// parameter (SPH-PROC-051).
let task_at (table: t_Table) (index: u8)
    : Prims.Pure (Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry = result in
          b2t (index >=. table.f_header.Hs_sophron_table.Layout.f_task_count <: bool) ==>
          b2t (~.(found #Hs_sophron_table.Layout.t_TaskEntry result <: bool) <: bool)) =
  if index >=. table.f_header.Hs_sophron_table.Layout.f_task_count
  then
    Core_models.Option.Option_None
    <:
    Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry
  else
    let offset:usize =
      Core_models.Num.impl_usize__saturating_add Hs_sophron_table.Layout.v_HEADER_LEN
        (Core_models.Num.impl_usize__wrapping_mul (Core_models.Convert.f_from #usize
                #u8
                #FStar.Tactics.Typeclasses.solve
                index
              <:
              usize)
            Hs_sophron_table.Layout.v_TASK_LEN
          <:
          usize)
    in
    read_task table.f_bytes offset

/// Gives task record `index`, or `None` when the index is not below the task count.
let impl__task (self: t_Table) (index: u8)
    : Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry = task_at self index

/// Tells whether task record `index` of `table` obeys the layout (SPH-PROC-051): the record reads
/// with a known band, its regions are inside the region records, and its grants word holds only
/// known grants.
let task_is_valid (table: t_Table) (index: u8) : bool =
  match
    impl__task table index <: Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry
  with
  | Core_models.Option.Option_Some task ->
    let v_end:u16 =
      Core_models.Num.impl_u16__saturating_add (Core_models.Convert.f_from #u16
            #u8
            #FStar.Tactics.Typeclasses.solve
            task.Hs_sophron_table.Layout.f_first_region
          <:
          u16)
        (Core_models.Convert.f_from #u16
            #u8
            #FStar.Tactics.Typeclasses.solve
            task.Hs_sophron_table.Layout.f_region_count
          <:
          u16)
    in
    v_end <=.
    (Core_models.Convert.f_from #u16
        #u8
        #FStar.Tactics.Typeclasses.solve
        table.f_header.Hs_sophron_table.Layout.f_region_count
      <:
      u16) &&
    impl__grants_valid table index
  | _ -> false

/// Gives the defect of task record `index` of `table`, or `None`.
let task_defect (table: t_Table) (index: u8)
    : Prims.Pure (Core_models.Option.t_Option t_ParseError)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option t_ParseError = result in
          b2t (is_clear result <: bool) ==> b2t (task_is_valid table index <: bool)) =
  match
    impl__task table index <: Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry
  with
  | Core_models.Option.Option_Some task ->
    let v_end:u16 =
      Core_models.Num.impl_u16__saturating_add (Core_models.Convert.f_from #u16
            #u8
            #FStar.Tactics.Typeclasses.solve
            task.Hs_sophron_table.Layout.f_first_region
          <:
          u16)
        (Core_models.Convert.f_from #u16
            #u8
            #FStar.Tactics.Typeclasses.solve
            task.Hs_sophron_table.Layout.f_region_count
          <:
          u16)
    in
    if
      v_end >.
      (Core_models.Convert.f_from #u16
          #u8
          #FStar.Tactics.Typeclasses.solve
          table.f_header.Hs_sophron_table.Layout.f_region_count
        <:
        u16)
    then
      Core_models.Option.Option_Some (ParseError_BadRegionRange <: t_ParseError)
      <:
      Core_models.Option.t_Option t_ParseError
    else
      if ~.(impl__grants_valid table index <: bool)
      then
        Core_models.Option.Option_Some (ParseError_BadGrant <: t_ParseError)
        <:
        Core_models.Option.t_Option t_ParseError
      else Core_models.Option.Option_None <: Core_models.Option.t_Option t_ParseError
  | _ ->
    Core_models.Option.Option_Some (ParseError_BadBand <: t_ParseError)
    <:
    Core_models.Option.t_Option t_ParseError

#push-options "--z3rlimit 100 --split_queries always"

/// Gives the first defect of the task records of `table`, or `None`.
/// The function is outside the impl block, and the loop keeps the first defect and does not return
/// early: hax reads no contract of a method here, and gives a loop with an early return no loop
/// invariant. The F\\* proof of [`Table::parse`] needs both (SPH-PROC-051).
let find_task_defect (table: t_Table)
    : Prims.Pure (Core_models.Option.t_Option t_ParseError)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option t_ParseError = result in
          b2t (is_clear result <: bool) ==>
          (forall (index: u8).
              b2t (index <. table.f_header.Hs_sophron_table.Layout.f_task_count <: bool) ==>
              b2t (task_is_valid table index <: bool))) =
  let defect:Core_models.Option.t_Option t_ParseError =
    Core_models.Option.Option_None <: Core_models.Option.t_Option t_ParseError
  in
  let defect:Core_models.Option.t_Option t_ParseError =
    Rust_primitives.Hax.Folds.fold_range (mk_u8 0)
      table.f_header.Hs_sophron_table.Layout.f_task_count
      (fun defect index ->
          let defect:Core_models.Option.t_Option t_ParseError = defect in
          let index:u8 = index in
          b2t (is_clear defect <: bool) ==>
          (forall (task: u8). b2t (task <. index <: bool) ==> b2t (task_is_valid table task <: bool)
          ))
      defect
      (fun defect index ->
          let defect:Core_models.Option.t_Option t_ParseError = defect in
          let index:u8 = index in
          let defect:Core_models.Option.t_Option t_ParseError =
            if is_clear defect
            then
              let defect:Core_models.Option.t_Option t_ParseError = task_defect table index in
              defect
            else defect
          in
          let _:Prims.unit =
            Hax_lib.assert_prop (forall (task: u8).
                  b2t (task <=. index <: bool) ==>
                  b2t ((task <. index <: bool) || (task =. index <: bool)))
          in
          let _:Prims.unit = () in
          defect)
  in
  defect

#pop-options

/// Tells whether task record `index` of a parse result obeys the layout (SPH-PROC-051). An error,
/// and an index not below the task count, satisfy it.
let parsed_task_is_valid (result: Core_models.Result.t_Result t_Table t_ParseError) (index: u8)
    : bool =
  match result <: Core_models.Result.t_Result t_Table t_ParseError with
  | Core_models.Result.Result_Ok table ->
    index >=. table.f_header.Hs_sophron_table.Layout.f_task_count || task_is_valid table index
  | _ -> true

let read_irq (bytes: t_Slice u8) (offset: usize)
    : Prims.Pure (Core_models.Option.t_Option Hs_sophron_table.Layout.t_IrqEntry)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option Hs_sophron_table.Layout.t_IrqEntry = result in
          b2t (fits bytes offset Hs_sophron_table.Layout.v_IRQ_LEN <: bool) ==>
          b2t (found #Hs_sophron_table.Layout.t_IrqEntry result <: bool)) =
  let fields:t_Fields = { f_bytes = bytes; f_base = offset } <: t_Fields in
  match
    impl_1__byte fields Hs_sophron_table.Layout.v_IRQ_NUMBER_OFFSET,
    impl_1__byte fields Hs_sophron_table.Layout.v_IRQ_OWNER_OFFSET,
    impl_1__word fields Hs_sophron_table.Layout.v_IRQ_BITS_OFFSET
    <:
    (Core_models.Option.t_Option u8 & Core_models.Option.t_Option u8 &
      Core_models.Option.t_Option u32)
  with
  | Core_models.Option.Option_Some irq,
  Core_models.Option.Option_Some owner,
  Core_models.Option.Option_Some bits ->
    Core_models.Option.Option_Some
    ({
        Hs_sophron_table.Layout.f_irq = irq;
        Hs_sophron_table.Layout.f_owner = owner;
        Hs_sophron_table.Layout.f_bits = bits
      }
      <:
      Hs_sophron_table.Layout.t_IrqEntry)
    <:
    Core_models.Option.t_Option Hs_sophron_table.Layout.t_IrqEntry
  | _ ->
    Core_models.Option.Option_None <: Core_models.Option.t_Option Hs_sophron_table.Layout.t_IrqEntry

#push-options "--z3rlimit 60"

/// Gives interrupt record `index` of `table` for [`Table::irq`].
let irq_at (table: t_Table) (index: u8)
    : Prims.Pure (Core_models.Option.t_Option Hs_sophron_table.Layout.t_IrqEntry)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option Hs_sophron_table.Layout.t_IrqEntry = result in
          record_agrees table
            (found #Hs_sophron_table.Layout.t_IrqEntry result <: bool)
            index
            table.f_header.Hs_sophron_table.Layout.f_irq_count) =
  if index >=. table.f_header.Hs_sophron_table.Layout.f_irq_count
  then
    Core_models.Option.Option_None <: Core_models.Option.t_Option Hs_sophron_table.Layout.t_IrqEntry
  else
    let offset:usize =
      Core_models.Num.impl_usize__saturating_add (Hs_sophron_table.Layout.records_len table.f_header
              .Hs_sophron_table.Layout.f_task_count
            (mk_u8 0)
            (mk_u8 0)
          <:
          usize)
        (Core_models.Num.impl_usize__wrapping_mul (Core_models.Convert.f_from #usize
                #u8
                #FStar.Tactics.Typeclasses.solve
                index
              <:
              usize)
            Hs_sophron_table.Layout.v_IRQ_LEN
          <:
          usize)
    in
    read_irq table.f_bytes offset

#pop-options

/// Gives interrupt record `index`, or `None` when the index is not below the count.
let impl__irq (self: t_Table) (index: u8)
    : Core_models.Option.t_Option Hs_sophron_table.Layout.t_IrqEntry = irq_at self index

let read_region (bytes: t_Slice u8) (offset: usize)
    : Prims.Pure (Core_models.Option.t_Option Hs_sophron_table.Layout.t_RegionEntry)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option Hs_sophron_table.Layout.t_RegionEntry = result in
          b2t (fits bytes offset Hs_sophron_table.Layout.v_REGION_LEN <: bool) ==>
          b2t (found #Hs_sophron_table.Layout.t_RegionEntry result <: bool)) =
  let fields:t_Fields = { f_bytes = bytes; f_base = offset } <: t_Fields in
  match
    impl_1__word fields Hs_sophron_table.Layout.v_REGION_BASE_OFFSET,
    impl_1__word fields Hs_sophron_table.Layout.v_REGION_SIZE_OFFSET,
    impl_1__word fields Hs_sophron_table.Layout.v_REGION_ATTRIBUTES_OFFSET
    <:
    (Core_models.Option.t_Option u32 & Core_models.Option.t_Option u32 &
      Core_models.Option.t_Option u32)
  with
  | Core_models.Option.Option_Some base,
  Core_models.Option.Option_Some size,
  Core_models.Option.Option_Some v_attributes ->
    Core_models.Option.Option_Some
    ({
        Hs_sophron_table.Layout.f_base = base;
        Hs_sophron_table.Layout.f_size = size;
        Hs_sophron_table.Layout.f_attributes = v_attributes
      }
      <:
      Hs_sophron_table.Layout.t_RegionEntry)
    <:
    Core_models.Option.t_Option Hs_sophron_table.Layout.t_RegionEntry
  | _ ->
    Core_models.Option.Option_None
    <:
    Core_models.Option.t_Option Hs_sophron_table.Layout.t_RegionEntry

#push-options "--z3rlimit 60"

/// Gives region record `index` of `table` for [`Table::region`].
let region_at (table: t_Table) (index: u8)
    : Prims.Pure (Core_models.Option.t_Option Hs_sophron_table.Layout.t_RegionEntry)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Option.t_Option Hs_sophron_table.Layout.t_RegionEntry = result in
          record_agrees table
            (found #Hs_sophron_table.Layout.t_RegionEntry result <: bool)
            index
            table.f_header.Hs_sophron_table.Layout.f_region_count) =
  if index >=. table.f_header.Hs_sophron_table.Layout.f_region_count
  then
    Core_models.Option.Option_None
    <:
    Core_models.Option.t_Option Hs_sophron_table.Layout.t_RegionEntry
  else
    let offset:usize =
      Core_models.Num.impl_usize__saturating_add (Hs_sophron_table.Layout.records_len table.f_header
              .Hs_sophron_table.Layout.f_task_count
            table.f_header.Hs_sophron_table.Layout.f_irq_count
            (mk_u8 0)
          <:
          usize)
        (Core_models.Num.impl_usize__wrapping_mul (Core_models.Convert.f_from #usize
                #u8
                #FStar.Tactics.Typeclasses.solve
                index
              <:
              usize)
            Hs_sophron_table.Layout.v_REGION_LEN
          <:
          usize)
    in
    read_region table.f_bytes offset

#pop-options

/// Gives region record `index`, or `None` when the index is not below the count.
let impl__region (self: t_Table) (index: u8)
    : Core_models.Option.t_Option Hs_sophron_table.Layout.t_RegionEntry = region_at self index

/// Tells whether each record accessor of `table` gives a record exactly for an index below its
/// count (SPH-PROC-051).
let accessors_agree (table: t_Table) (index: u8) : bool =
  let header:Hs_sophron_table.Layout.t_TableHeader = table.f_header in
  (found #Hs_sophron_table.Layout.t_TaskEntry
      (impl__task table index <: Core_models.Option.t_Option Hs_sophron_table.Layout.t_TaskEntry)
    <:
    bool) =.
  (index <. header.Hs_sophron_table.Layout.f_task_count <: bool) &&
  (found #Hs_sophron_table.Layout.t_IrqEntry
      (impl__irq table index <: Core_models.Option.t_Option Hs_sophron_table.Layout.t_IrqEntry)
    <:
    bool) =.
  (index <. header.Hs_sophron_table.Layout.f_irq_count <: bool) &&
  (found #Hs_sophron_table.Layout.t_RegionEntry
      (impl__region table index <: Core_models.Option.t_Option Hs_sophron_table.Layout.t_RegionEntry
      )
    <:
    bool) =.
  (index <. header.Hs_sophron_table.Layout.f_region_count <: bool)

/// Tells whether each record accessor of a parse result gives a record exactly for an index below
/// its count (SPH-PROC-051). An error satisfies it.
let parsed_accessors_agree (result: Core_models.Result.t_Result t_Table t_ParseError) (index: u8)
    : bool =
  match result <: Core_models.Result.t_Result t_Table t_ParseError with
  | Core_models.Result.Result_Ok table -> accessors_agree table index
  | _ -> true

#push-options "--z3rlimit 100 --split_queries always"

/// Parses and validates the table structure for [`Table::parse`].
/// The function is outside the impl block, because hax reads no contract of a method of an impl
/// block with a lifetime parameter (SPH-PROC-051).
let parse_table (bytes: t_Slice u8)
    : Prims.Pure (Core_models.Result.t_Result t_Table t_ParseError)
      Prims.l_True
      (ensures
        fun result ->
          let result:Core_models.Result.t_Result t_Table t_ParseError = result in
          b2t (parse_obeys_the_layout bytes result <: bool) /\
          (forall (index: u8). b2t (parsed_task_is_valid result index <: bool)) /\
          (forall (index: u8). b2t (parsed_accessors_agree result index <: bool))) =
  match read_header bytes <: Core_models.Option.t_Option Hs_sophron_table.Layout.t_TableHeader with
  | Core_models.Option.Option_Some header ->
    let magic_ok:bool =
      (read_u32 bytes Hs_sophron_table.Layout.v_MAGIC_OFFSET <: Core_models.Option.t_Option u32) =.
      (Core_models.Option.Option_Some Hs_sophron_table.Layout.v_MAGIC
        <:
        Core_models.Option.t_Option u32)
    in
    if ~.magic_ok
    then
      Core_models.Result.Result_Err (ParseError_BadMagic <: t_ParseError)
      <:
      Core_models.Result.t_Result t_Table t_ParseError
    else
      let version_ok:bool =
        (read_u16 bytes Hs_sophron_table.Layout.v_VERSION_OFFSET <: Core_models.Option.t_Option u16) =.
        (Core_models.Option.Option_Some Hs_sophron_table.Layout.v_VERSION
          <:
          Core_models.Option.t_Option u16)
      in
      if ~.version_ok
      then
        Core_models.Result.Result_Err (ParseError_BadVersion <: t_ParseError)
        <:
        Core_models.Result.t_Result t_Table t_ParseError
      else
        let known:u32 = Hs_sophron_table.Layout.v_FLAGS_WORD_KNOWN in
        let flags_ok:bool =
          ((Core_models.Option.impl__unwrap_or #u32
                (read_u32 bytes Hs_sophron_table.Layout.v_FLAGS_OFFSET
                  <:
                  Core_models.Option.t_Option u32)
                (mk_u32 0)
              <:
              u32) &.
            (~.known <: u32)
            <:
            u32) =.
          mk_u32 0
        in
        if ~.flags_ok
        then
          Core_models.Result.Result_Err (ParseError_BadFlags <: t_ParseError)
          <:
          Core_models.Result.t_Result t_Table t_ParseError
        else
          let expected:usize =
            Hs_sophron_table.Layout.table_len header.Hs_sophron_table.Layout.f_task_count
              header.Hs_sophron_table.Layout.f_irq_count
              header.Hs_sophron_table.Layout.f_region_count
          in
          if (Core_models.Slice.impl__len #u8 bytes <: usize) <. expected
          then
            Core_models.Result.Result_Err (ParseError_TooShort <: t_ParseError)
            <:
            Core_models.Result.t_Result t_Table t_ParseError
          else
            if (Core_models.Slice.impl__len #u8 bytes <: usize) >. expected
            then
              Core_models.Result.Result_Err (ParseError_TooLong <: t_ParseError)
              <:
              Core_models.Result.t_Result t_Table t_ParseError
            else
              let table:t_Table = { f_bytes = bytes; f_header = header } <: t_Table in
              (match find_task_defect table <: Core_models.Option.t_Option t_ParseError with
                | Core_models.Option.Option_Some defect ->
                  Core_models.Result.Result_Err defect
                  <:
                  Core_models.Result.t_Result t_Table t_ParseError
                | _ ->
                  Core_models.Result.Result_Ok table
                  <:
                  Core_models.Result.t_Result t_Table t_ParseError)
  | _ ->
    Core_models.Result.Result_Err (ParseError_TooShort <: t_ParseError)
    <:
    Core_models.Result.t_Result t_Table t_ParseError

#pop-options

/// Parses and validates the table structure.
/// # Errors
/// Gives the first structural defect found.
let impl__parse (bytes: t_Slice u8) : Core_models.Result.t_Result t_Table t_ParseError =
  parse_table bytes
