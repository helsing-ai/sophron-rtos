// @relation(SPH-KRN-087, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The task capacity and the interrupt capacity of the build (SPH-KRN-087).
//!
//! The build script reads each capacity from the build setting, and the crate selects the width of
//! each mask from it. Bit `n` of a [`TaskMask`] stands for task `n`, and bit `n` of an [`IrqMask`]
//! stands for interrupt record `n`.

/// A set of tasks: one bit for each task of the task capacity.
#[cfg(not(any(sophron_tasks = "64", sophron_tasks = "128")))]
pub type TaskMask = u32;
/// A set of tasks: one bit for each task of the task capacity.
#[cfg(sophron_tasks = "64")]
pub type TaskMask = u64;
/// A set of tasks: one bit for each task of the task capacity.
#[cfg(sophron_tasks = "128")]
pub type TaskMask = u128;

/// A set of interrupt records: one bit for each interrupt of the interrupt capacity.
#[cfg(not(any(sophron_interrupts = "64", sophron_interrupts = "128")))]
pub type IrqMask = u32;
/// A set of interrupt records: one bit for each interrupt of the interrupt capacity.
#[cfg(sophron_interrupts = "64")]
pub type IrqMask = u64;
/// A set of interrupt records: one bit for each interrupt of the interrupt capacity.
#[cfg(sophron_interrupts = "128")]
pub type IrqMask = u128;

/// The task capacity: the largest number of tasks in a system, the width of a [`TaskMask`].
pub const MAX_TASKS: usize = TASK_MASK_BYTES * 8;

/// The interrupt capacity: the largest number of interrupts of one core, the width of an
/// [`IrqMask`].
pub const MAX_INTERRUPTS: usize = IRQ_MASK_BYTES * 8;

/// The number of bytes of a [`TaskMask`], and of each task mask field of the image table.
#[cfg(not(any(sophron_tasks = "64", sophron_tasks = "128")))]
pub const TASK_MASK_BYTES: usize = 4;
/// The number of bytes of a [`TaskMask`], and of each task mask field of the image table.
#[cfg(sophron_tasks = "64")]
pub const TASK_MASK_BYTES: usize = 8;
/// The number of bytes of a [`TaskMask`], and of each task mask field of the image table.
#[cfg(sophron_tasks = "128")]
pub const TASK_MASK_BYTES: usize = 16;

/// The number of bytes of an [`IrqMask`].
#[cfg(not(any(sophron_interrupts = "64", sophron_interrupts = "128")))]
const IRQ_MASK_BYTES: usize = 4;
/// The number of bytes of an [`IrqMask`].
#[cfg(sophron_interrupts = "64")]
const IRQ_MASK_BYTES: usize = 8;
/// The number of bytes of an [`IrqMask`].
#[cfg(sophron_interrupts = "128")]
const IRQ_MASK_BYTES: usize = 16;

/// The task capacity as it is written into the image table (SPH-KRN-088).
#[cfg(not(any(sophron_tasks = "64", sophron_tasks = "128")))]
pub const TASK_CAPACITY: u8 = 32;
/// The task capacity as it is written into the image table (SPH-KRN-088).
#[cfg(sophron_tasks = "64")]
pub const TASK_CAPACITY: u8 = 64;
/// The task capacity as it is written into the image table (SPH-KRN-088).
#[cfg(sophron_tasks = "128")]
pub const TASK_CAPACITY: u8 = 128;

/// The interrupt capacity as it is written into the image table (SPH-KRN-088).
#[cfg(not(any(sophron_interrupts = "64", sophron_interrupts = "128")))]
pub const INTERRUPT_CAPACITY: u8 = 32;
/// The interrupt capacity as it is written into the image table (SPH-KRN-088).
#[cfg(sophron_interrupts = "64")]
pub const INTERRUPT_CAPACITY: u8 = 64;
/// The interrupt capacity as it is written into the image table (SPH-KRN-088).
#[cfg(sophron_interrupts = "128")]
pub const INTERRUPT_CAPACITY: u8 = 128;

/// The number of parts of the fault record at the task capacity: one part for each 32 tasks
/// (SPH-KRN-064).
#[cfg(not(any(sophron_tasks = "64", sophron_tasks = "128")))]
pub const FAULT_PARTS: u8 = 1;
/// The number of parts of the fault record at the task capacity: one part for each 32 tasks
/// (SPH-KRN-064).
#[cfg(sophron_tasks = "64")]
pub const FAULT_PARTS: u8 = 2;
/// The number of parts of the fault record at the task capacity: one part for each 32 tasks
/// (SPH-KRN-064).
#[cfg(sophron_tasks = "128")]
pub const FAULT_PARTS: u8 = 4;

/// Gives the bit of record `index` in a mask of interrupt records, or 0 when the index is not below
/// the interrupt capacity.
///
/// The function compares the index with the capacity and does not call `checked_shl`, because the
/// F\* library of the hax pin gives no model of `checked_shl` (SPH-PROC-059).
pub fn irq_bit(index: usize) -> IrqMask {
    if index >= MAX_INTERRUPTS {
        return 0;
    }
    IrqMask::from(1u8) << index
}

/// Tells whether bit `index` of a mask of interrupt records is set (SPH-PROC-059, SPH-PROC-060).
/// The lemmas after it give F\* the bit rules of `&`, `|`, `!` and [`irq_bit`] at the default
/// interrupt capacity, so that a proof states each mask bit by bit; F\* proves each of them.
#[cfg(hax)]
#[cfg(not(any(sophron_interrupts = "64", sophron_interrupts = "128")))]
#[hax_lib::fstar::after(
    r#"
let lemma_get_bit_zero (k: usize {v k < 32}) : Lemma (get_bit (mk_u32 0) k == 0) =
  reveal_opaque (`%get_bit) (get_bit #U32);
  FStar.Math.Lemmas.small_div 0 (pow2 (v k))

let lemma_get_bit_one_shl (#u: inttype) (n: int_t u {v n >= 0 /\ v n < 32}) (k: usize {v k < 32})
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

let lemma_irq_has_bit_zero_raw (n: usize)
    : Lemma (requires v n < 32) (ensures irq_has_bit (mk_u32 0) n == false) =
  logand_lemma (mk_u32 0) (irq_bit n)

let lemma_irq_has_bit_get_bit (x: u32) (n: usize {v n < 32})
    : Lemma (irq_has_bit x n <==> get_bit x n == 1) =
  let b = mk_u32 1 <<! n in
  let y = x &. b in
  let aux (k: usize {v k < 32}) : Lemma (get_bit y k == (if v k = v n then get_bit x k else 0)) =
    lemma_get_bit_one_shl n k
  in
  Classical.forall_intro aux;
  Classical.forall_intro lemma_get_bit_zero;
  if get_bit x n = 0 then lemma_int_t_eq_via_bits y (mk_u32 0)
  else (aux n; lemma_get_bit_zero n)

let lemma_irq_has_bit_or (x: u32) (i n: usize)
    : Lemma (requires v n < 32)
      (ensures irq_has_bit (x |. irq_bit i) n == (irq_has_bit x n || v i = v n))
      [SMTPat (irq_has_bit (x |. irq_bit i) n)] =
  lemma_irq_has_bit_get_bit x n;
  if v i >= 32 then logor_lemma x (mk_u32 0)
  else begin
    assert (irq_bit i == (mk_u32 1 <<! i));
    lemma_irq_has_bit_get_bit (x |. irq_bit i) n;
    lemma_get_bit_one_shl i n
  end

let lemma_irq_has_bit_and (x y: u32) (n: usize)
    : Lemma (requires v n < 32)
      (ensures irq_has_bit (x &. y) n == (irq_has_bit x n && irq_has_bit y n))
      [SMTPat (irq_has_bit (x &. y) n)] =
  lemma_irq_has_bit_get_bit x n;
  lemma_irq_has_bit_get_bit y n;
  lemma_irq_has_bit_get_bit (x &. y) n

let lemma_irq_has_bit_not (x: u32) (n: usize)
    : Lemma (requires v n < 32)
      (ensures irq_has_bit (~.x) n == not (irq_has_bit x n))
      [SMTPat (irq_has_bit (~.x) n)] =
  lemma_irq_has_bit_get_bit x n;
  lemma_irq_has_bit_get_bit (~.x) n

let lemma_irq_has_bit_max (n: usize)
    : Lemma (requires v n < 32) (ensures irq_has_bit (mk_u32 4294967295) n == true)
      [SMTPat (irq_has_bit (mk_u32 4294967295) n)] =
  lemma_irq_has_bit_get_bit (mk_u32 4294967295) n;
  lemma_irq_has_bit_get_bit (~.(mk_u32 0)) n;
  lognot_lemma (mk_u32 0);
  lemma_get_bit_zero n

let lemma_irq_has_bit_own (i n: usize)
    : Lemma (requires v n < 32)
      (ensures irq_has_bit (irq_bit i) n == (v i = v n))
      [SMTPat (irq_has_bit (irq_bit i) n)] =
  logor_lemma (irq_bit i) (mk_u32 0);
  lemma_irq_has_bit_or (mk_u32 0) i n;
  lemma_irq_has_bit_zero_raw n;
  assert ((mk_u32 0 |. irq_bit i) == irq_bit i)

let lemma_irq_has_bit_zero (n: usize)
    : Lemma (requires v n < 32) (ensures irq_has_bit (mk_u32 0) n == false)
      [SMTPat (irq_has_bit (mk_u32 0) n)] =
  lemma_irq_has_bit_zero_raw n
"#
)]
pub fn irq_has_bit(mask: IrqMask, index: usize) -> bool {
    mask & irq_bit(index) != 0
}
