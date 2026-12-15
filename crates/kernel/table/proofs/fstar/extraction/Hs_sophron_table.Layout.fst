module Hs_sophron_table.Layout
#set-options "--fuel 0 --ifuel 1 --z3rlimit 15"
open FStar.Mul
open Core_models

/// The magic number at the start of the table: `SPH1` in ASCII, little-endian.
let v_MAGIC: u32 = mk_u32 826822739

/// The layout version. It stays 1 until the first release candidate; a change of the layout after
/// that takes the next version.
let v_VERSION: u16 = mk_u16 1

/// The largest restart window in the 24-bit field of the task record, in seconds.
let v_MAX_RESTART_WINDOW_S: u32 = mk_u32 16777215

/// The size of a `u32` field in bytes.
let v_WORD: usize = mk_usize 4

/// The offset of the magic number in the header.
let v_MAGIC_OFFSET: usize = mk_usize 0

/// The offset of the layout version, a `u16`, in the header.
let v_VERSION_OFFSET: usize = v_MAGIC_OFFSET +! v_WORD

/// The offset of the task count in the header.
let v_TASK_COUNT_OFFSET: usize = v_VERSION_OFFSET +! mk_usize 2

/// The offset of the interrupt count in the header.
let v_IRQ_COUNT_OFFSET: usize = v_TASK_COUNT_OFFSET +! mk_usize 1

/// The offset of the region count in the header.
let v_REGION_COUNT_OFFSET: usize = v_IRQ_COUNT_OFFSET +! mk_usize 1

/// The offset of the region limit in the header.
let v_REGION_LIMIT_OFFSET: usize = v_REGION_COUNT_OFFSET +! mk_usize 1

/// The offset of the MPU flags in the header.
let v_MPU_FLAGS_OFFSET: usize = v_REGION_LIMIT_OFFSET +! mk_usize 1

/// The offset of the task index of the supervisor in the header.
let v_SUPERVISOR_OFFSET: usize = v_MPU_FLAGS_OFFSET +! mk_usize 1

/// The offset of the fault notification bits, a `u32`, in the header.
let v_FAULT_BITS_OFFSET: usize = v_SUPERVISOR_OFFSET +! mk_usize 1

/// The offset of the flags byte in the header. The flags word holds the flags, the core index, the
/// task capacity and the interrupt capacity, one byte each.
let v_FLAGS_OFFSET: usize = v_FAULT_BITS_OFFSET +! v_WORD

/// The offset of the core index in the header: the core that runs the kernel of this table part,
/// 0 for the first core (SPH-MC-006).
let v_CORE_OFFSET: usize = v_FLAGS_OFFSET +! mk_usize 1

/// The offset of the task capacity in the header (SPH-KRN-088).
let v_TASK_CAPACITY_OFFSET: usize = v_CORE_OFFSET +! mk_usize 1

/// The offset of the interrupt capacity in the header (SPH-KRN-088).
let v_INTERRUPT_CAPACITY_OFFSET: usize = v_TASK_CAPACITY_OFFSET +! mk_usize 1

/// The header length in bytes.
let v_HEADER_LEN: usize = v_INTERRUPT_CAPACITY_OFFSET +! mk_usize 1

/// Header flag: the build tool built the image in a debug profile (SPH-BLD-023, SPH-KRN-082).
let v_FLAG_DEBUG_IMAGE: u8 = mk_u8 1

/// The bits of the flags word that hold a defined flag or a byte after the flags: the core index
/// and the two capacities. Each other bit is reserved and zero.
let v_FLAGS_WORD_KNOWN: u32 =
  Core_models.Num.impl_u32__from_le_bytes (let list =
        [
          v_FLAG_DEBUG_IMAGE;
          Core_models.Num.impl_u8__MAX;
          Core_models.Num.impl_u8__MAX;
          Core_models.Num.impl_u8__MAX
        ]
      in
      FStar.Pervasives.assert_norm (Prims.eq2 (List.Tot.length list) 4);
      Rust_primitives.Hax.array_of_list 4 list)

/// The offset of the name in a task record.
let v_NAME_OFFSET: usize = mk_usize 0

/// The offset of the interrupt number in an interrupt record.
let v_IRQ_NUMBER_OFFSET: usize = mk_usize 0

/// The offset of the task index of the owner in an interrupt record.
let v_IRQ_OWNER_OFFSET: usize = v_IRQ_NUMBER_OFFSET +! mk_usize 1

/// The offset of the notification bits in an interrupt record. The two bytes before it are zero.
let v_IRQ_BITS_OFFSET: usize = v_WORD

/// The interrupt record length in bytes.
let v_IRQ_LEN: usize = v_IRQ_BITS_OFFSET +! v_WORD

/// The offset of the base address in a region record.
let v_REGION_BASE_OFFSET: usize = mk_usize 0

/// The offset of the size in a region record.
let v_REGION_SIZE_OFFSET: usize = v_REGION_BASE_OFFSET +! v_WORD

/// The offset of the attributes in a region record.
let v_REGION_ATTRIBUTES_OFFSET: usize = v_REGION_SIZE_OFFSET +! v_WORD

/// The region record length in bytes.
let v_REGION_LEN: usize = v_REGION_ATTRIBUTES_OFFSET +! v_WORD

/// The offset of the start address in the kernel image record (SPH-BLD-049).
let v_KERNEL_START_OFFSET: usize = mk_usize 0

/// The offset of the length in the kernel image record.
let v_KERNEL_LENGTH_OFFSET: usize = v_KERNEL_START_OFFSET +! v_WORD

/// The offset of the CRC-32C in the kernel image record.
let v_KERNEL_CRC_OFFSET: usize = v_KERNEL_LENGTH_OFFSET +! v_WORD

/// The length of the kernel image record: start address `u32`, length `u32` and CRC-32C `u32`
/// (SPH-BLD-049).
let v_KERNEL_IMAGE_LEN: usize = v_KERNEL_CRC_OFFSET +! v_WORD

/// The offset of the length in a task image record.
let v_TASK_IMAGE_LENGTH_OFFSET: usize = mk_usize 0

/// The offset of the CRC-32C in a task image record.
let v_TASK_IMAGE_CRC_OFFSET: usize = v_TASK_IMAGE_LENGTH_OFFSET +! v_WORD

/// The length of a task image record: length `u32` and CRC-32C `u32` (SPH-BLD-049).
let v_TASK_IMAGE_LEN: usize = v_TASK_IMAGE_CRC_OFFSET +! v_WORD

/// The length of the CRC-32C of the table, the last field of the table (SPH-BLD-049).
let v_TABLE_CRC_LEN: usize = v_WORD

/// Grant: the task may fault another task with the fault report (SPH-KRN-080).
let v_GRANT_FAULT_REPORT: u8 = mk_u8 1

/// Grant: the task may read the state of a task (SPH-KRN-081).
let v_GRANT_TASK_STATE: u8 = mk_u8 1 <<! mk_i32 1

/// Grant: the task may run the next step of the self-test list of the target (SPH-SHIM-060). Only a
/// safety task holds it (SPH-KRN-086).
let v_GRANT_SELF_TEST: u8 = mk_u8 1 <<! mk_i32 2

/// The length of a task name field in bytes.
let v_NAME_LEN: usize = mk_usize 16

/// The offset of the band in a task record.
let v_BAND_OFFSET: usize = v_NAME_OFFSET +! v_NAME_LEN

/// The offset of the priority in a task record.
let v_PRIORITY_OFFSET: usize = v_BAND_OFFSET +! mk_usize 1

/// The offset of the index of the first region record of the task in a task record.
let v_FIRST_REGION_OFFSET: usize = v_PRIORITY_OFFSET +! mk_usize 1

/// The offset of the number of region records of the task in a task record.
let v_TASK_REGION_COUNT_OFFSET: usize = v_FIRST_REGION_OFFSET +! mk_usize 1

/// The offset of the restart word in a task record: N in its low byte, and T in seconds in its
/// three high bytes (SPH-SUP-003).
let v_RESTART_OFFSET: usize = v_TASK_REGION_COUNT_OFFSET +! mk_usize 1

/// The offset of the budget in a task record.
let v_BUDGET_OFFSET: usize = v_RESTART_OFFSET +! v_WORD

/// The offset of the stack size in a task record.
let v_STACK_OFFSET: usize = v_BUDGET_OFFSET +! v_WORD

/// The offset of the send mask in a task record. The send mask and the post mask each hold
/// [`TASK_MASK_BYTES`] bytes, the width of the task capacity (SPH-BLD-054).
let v_SEND_MASK_OFFSET: usize = v_STACK_OFFSET +! v_WORD

/// The offset of the post mask in a task record.
let v_POST_MASK_OFFSET: usize = v_SEND_MASK_OFFSET +! Hs_sophron_task.Capacity.v_TASK_MASK_BYTES

/// The offset of the period in a task record.
let v_PERIOD_OFFSET: usize = v_POST_MASK_OFFSET +! Hs_sophron_task.Capacity.v_TASK_MASK_BYTES

/// The offset of the period budget in a task record.
let v_PERIOD_BUDGET_OFFSET: usize = v_PERIOD_OFFSET +! v_WORD

/// The offset of the grants byte in a task record. The three bytes after it are zero.
let v_GRANTS_OFFSET: usize = v_PERIOD_BUDGET_OFFSET +! v_WORD

/// The task record length in bytes.
let v_TASK_LEN: usize = v_GRANTS_OFFSET +! v_WORD

/// Region attribute: readable.
let v_REGION_READ: u32 = mk_u32 1

/// Region attribute: writable.
let v_REGION_WRITE: u32 = mk_u32 1 <<! mk_i32 1

/// Region attribute: executable.
let v_REGION_EXECUTE: u32 = mk_u32 1 <<! mk_i32 2

/// Region attribute: device memory.
let v_REGION_DEVICE: u32 = mk_u32 1 <<! mk_i32 3

/// Region attribute: memory shared with another bus initiator, for example a DMA buffer. It is not
/// cached, and the kernel copies no request or reply from or into it (SPH-BLD-018, SPH-SHIM-026).
let v_REGION_SHARED: u32 = mk_u32 1 <<! mk_i32 4

/// Region attribute: the region holds a secret, which the safe-state operation sets to zero after
/// the controlled pins are inactive (SPH-PORT-100).
let v_REGION_SECRET: u32 = mk_u32 1 <<! mk_i32 5

/// MPU flag: the default memory map is disabled for unprivileged code.
let v_MPU_BACKGROUND_DISABLED: u8 = mk_u8 1

/// MPU flag: the regions obey the PMSAv8 rules, a base and a size in multiples of 32 bytes. When the
/// flag is clear, the regions obey the PMSAv7 rules, a power-of-two size on its own alignment
/// (SPH-BLD-007).
let v_MPU_PMSAV8: u8 = mk_u8 1 <<! mk_i32 1

/// MPU flag: the regions obey the NAPOT rules of the RISC-V physical memory protection unit, a
/// power-of-two size on its own alignment of at least 32 bytes. An Arm architecture layer refuses a
/// table with the flag (SPH-BLD-005, SPH-ARCH-RV32-005).
let v_MPU_NAPOT: u8 = mk_u8 1 <<! mk_i32 2

/// The scope of a task. The order from the highest band is safety, QM, unclaimed (SPH-STK-052).
type t_Band =
  | Band_Safety : t_Band
  | Band_Qm : t_Band
  | Band_Unclaimed : t_Band

let t_Band_cast_to_repr (x: t_Band) : isize =
  match x <: t_Band with
  | Band_Safety  -> mk_isize 0
  | Band_Qm  -> mk_isize 1
  | Band_Unclaimed  -> mk_isize 2

let impl_1: Core_models.Clone.t_Clone t_Band =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_2': Core_models.Marker.t_Copy t_Band

unfold
let impl_2 = impl_2'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_3': Core_models.Fmt.t_Debug t_Band

unfold
let impl_3 = impl_3'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_4': Core_models.Marker.t_StructuralPartialEq t_Band

unfold
let impl_4 = impl_4'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_5': Core_models.Cmp.t_PartialEq t_Band t_Band

unfold
let impl_5 = impl_5'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_6': Core_models.Cmp.t_Eq t_Band

unfold
let impl_6 = impl_6'

/// Gives the byte of the band in the table. The byte is also the rank: a smaller byte is a
/// higher band.
let impl_Band__to_byte (self: t_Band) : u8 =
  if self =. (Band_Safety <: t_Band)
  then mk_u8 0
  else if self =. (Band_Qm <: t_Band) then mk_u8 1 else mk_u8 2

/// Gives the band of a byte, or `None` for an unknown byte.
let impl_Band__from_byte (byte: u8) : Core_models.Option.t_Option t_Band =
  if byte =. mk_u8 0
  then Core_models.Option.Option_Some (Band_Safety <: t_Band) <: Core_models.Option.t_Option t_Band
  else
    if byte =. mk_u8 1
    then Core_models.Option.Option_Some (Band_Qm <: t_Band) <: Core_models.Option.t_Option t_Band
    else
      if byte =. mk_u8 2
      then
        Core_models.Option.Option_Some (Band_Unclaimed <: t_Band)
        <:
        Core_models.Option.t_Option t_Band
      else Core_models.Option.Option_None <: Core_models.Option.t_Option t_Band

/// Tells whether this band is above `other` (SPH-STK-052).
let impl_Band__is_above (self other: t_Band) : bool =
  (impl_Band__to_byte self <: u8) <. (impl_Band__to_byte other <: u8)

/// The table header.
type t_TableHeader = {
  f_task_count:u8;
  f_irq_count:u8;
  f_region_count:u8;
  f_region_limit:u8;
  f_mpu_flags:u8;
  f_supervisor:u8;
  f_fault_bits:u32;
  f_debug_image:bool;
  f_core:u8;
  f_task_capacity:u8;
  f_interrupt_capacity:u8
}

let impl_7: Core_models.Clone.t_Clone t_TableHeader =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_8': Core_models.Marker.t_Copy t_TableHeader

unfold
let impl_8 = impl_8'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_9': Core_models.Fmt.t_Debug t_TableHeader

unfold
let impl_9 = impl_9'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_10': Core_models.Marker.t_StructuralPartialEq t_TableHeader

unfold
let impl_10 = impl_10'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_11': Core_models.Cmp.t_PartialEq t_TableHeader t_TableHeader

unfold
let impl_11 = impl_11'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_12': Core_models.Cmp.t_Eq t_TableHeader

unfold
let impl_12 = impl_12'

/// One task record.
type t_TaskEntry = {
  f_name:t_Array u8 (mk_usize 16);
  f_band:t_Band;
  f_priority:u8;
  f_first_region:u8;
  f_region_count:u8;
  f_restart_times:u8;
  f_restart_window_s:u32;
  f_budget_us:u32;
  f_stack_bytes:u32;
  f_send_mask:u32;
  f_post_mask:u32;
  f_period_us:u32;
  f_period_budget_us:u32;
  f_grants:u8
}

let impl_13: Core_models.Clone.t_Clone t_TaskEntry =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_14': Core_models.Marker.t_Copy t_TaskEntry

unfold
let impl_14 = impl_14'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_15': Core_models.Fmt.t_Debug t_TaskEntry

unfold
let impl_15 = impl_15'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_16': Core_models.Marker.t_StructuralPartialEq t_TaskEntry

unfold
let impl_16 = impl_16'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_17': Core_models.Cmp.t_PartialEq t_TaskEntry t_TaskEntry

unfold
let impl_17 = impl_17'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_18': Core_models.Cmp.t_Eq t_TaskEntry

unfold
let impl_18 = impl_18'

/// One interrupt record.
type t_IrqEntry = {
  f_irq:u8;
  f_owner:u8;
  f_bits:u32
}

let impl_19: Core_models.Clone.t_Clone t_IrqEntry =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_20': Core_models.Marker.t_Copy t_IrqEntry

unfold
let impl_20 = impl_20'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_21': Core_models.Fmt.t_Debug t_IrqEntry

unfold
let impl_21 = impl_21'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_22': Core_models.Marker.t_StructuralPartialEq t_IrqEntry

unfold
let impl_22 = impl_22'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_23': Core_models.Cmp.t_PartialEq t_IrqEntry t_IrqEntry

unfold
let impl_23 = impl_23'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_24': Core_models.Cmp.t_Eq t_IrqEntry

unfold
let impl_24 = impl_24'

/// One region record.
type t_RegionEntry = {
  f_base:u32;
  f_size:u32;
  f_attributes:u32
}

let impl_25: Core_models.Clone.t_Clone t_RegionEntry =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_26': Core_models.Marker.t_Copy t_RegionEntry

unfold
let impl_26 = impl_26'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_27': Core_models.Fmt.t_Debug t_RegionEntry

unfold
let impl_27 = impl_27'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_28': Core_models.Marker.t_StructuralPartialEq t_RegionEntry

unfold
let impl_28 = impl_28'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_29': Core_models.Cmp.t_PartialEq t_RegionEntry t_RegionEntry

unfold
let impl_29 = impl_29'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_30': Core_models.Cmp.t_Eq t_RegionEntry

unfold
let impl_30 = impl_30'

/// The kernel image: the loadable content of the kernel executable from its lowest load address to
/// the start of the image table (SPH-BLD-049).
type t_KernelImage = {
  f_start:u32;
  f_length:u32;
  f_crc:u32
}

let impl_31: Core_models.Clone.t_Clone t_KernelImage =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_32': Core_models.Marker.t_Copy t_KernelImage

unfold
let impl_32 = impl_32'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_33': Core_models.Fmt.t_Debug t_KernelImage

unfold
let impl_33 = impl_33'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_34': Core_models.Marker.t_StructuralPartialEq t_KernelImage

unfold
let impl_34 = impl_34'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_35': Core_models.Cmp.t_PartialEq t_KernelImage t_KernelImage

unfold
let impl_35 = impl_35'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_36': Core_models.Cmp.t_Eq t_KernelImage

unfold
let impl_36 = impl_36'

/// A task image: the loadable content of a task executable from the base of its code region
/// (SPH-BLD-049).
type t_TaskImage = {
  f_length:u32;
  f_crc:u32
}

let impl_37: Core_models.Clone.t_Clone t_TaskImage =
  { f_clone = (fun x -> x); f_clone_pre = (fun _ -> True); f_clone_post = (fun _ _ -> True) }

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_38': Core_models.Marker.t_Copy t_TaskImage

unfold
let impl_38 = impl_38'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_39': Core_models.Fmt.t_Debug t_TaskImage

unfold
let impl_39 = impl_39'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_40': Core_models.Marker.t_StructuralPartialEq t_TaskImage

unfold
let impl_40 = impl_40'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_41': Core_models.Cmp.t_PartialEq t_TaskImage t_TaskImage

unfold
let impl_41 = impl_41'

[@@ FStar.Tactics.Typeclasses.tcinstance]
assume
val impl_42': Core_models.Cmp.t_Eq t_TaskImage

unfold
let impl_42 = impl_42'

/// Gives the offset of the kernel image record: the length of the header and of the task, interrupt
/// and region records.
/// The counts are `u8`, and a task record holds at most 76 bytes at the largest task capacity, so
/// the largest result is 20 + 255 × 96 = 24 500 bytes, and no operation wraps on any target word
/// size. The products use `wrapping_mul` because the F\* library of the
/// hax pin gives no model of `saturating_mul` (SPH-PROC-051).
let records_len (task_count irq_count region_count: u8) : usize =
  let tasks:usize =
    Core_models.Num.impl_usize__wrapping_mul (Core_models.Convert.f_from #usize
          #u8
          #FStar.Tactics.Typeclasses.solve
          task_count
        <:
        usize)
      v_TASK_LEN
  in
  let irqs:usize =
    Core_models.Num.impl_usize__wrapping_mul (Core_models.Convert.f_from #usize
          #u8
          #FStar.Tactics.Typeclasses.solve
          irq_count
        <:
        usize)
      v_IRQ_LEN
  in
  let regions:usize =
    Core_models.Num.impl_usize__wrapping_mul (Core_models.Convert.f_from #usize
          #u8
          #FStar.Tactics.Typeclasses.solve
          region_count
        <:
        usize)
      v_REGION_LEN
  in
  Core_models.Num.impl_usize__saturating_add (Core_models.Num.impl_usize__saturating_add (Core_models.Num.impl_usize__saturating_add
            v_HEADER_LEN
            tasks
          <:
          usize)
        irqs
      <:
      usize)
    regions

/// Gives the table length in bytes for the given counts: the records, the kernel image record, a
/// task image record for each task, and the CRC of the table (SPH-BLD-049).
/// The largest result is 24 500 + 12 + 255 × 8 + 4 = 26 556 bytes, below 2^16.
let table_len (task_count irq_count region_count: u8) : usize =
  let images:usize =
    Core_models.Num.impl_usize__wrapping_mul (Core_models.Convert.f_from #usize
          #u8
          #FStar.Tactics.Typeclasses.solve
          task_count
        <:
        usize)
      v_TASK_IMAGE_LEN
  in
  Core_models.Num.impl_usize__saturating_add (Core_models.Num.impl_usize__saturating_add (Core_models.Num.impl_usize__saturating_add
            (records_len task_count irq_count region_count <: usize)
            v_KERNEL_IMAGE_LEN
          <:
          usize)
        images
      <:
      usize)
    v_TABLE_CRC_LEN
