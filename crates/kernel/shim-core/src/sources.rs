// @relation(SPH-PORT-066, SPH-SHIM-023, SPH-SHIM-048, SPH-SHIM-049, SPH-SHIM-055, SPH-PROC-060, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The decisions of the shim core for the sources of a shared interrupt line (SPH-PORT-066): which
//! source events to give the kernel core, which to hold while their sources are masked, and whether
//! a line stays enabled. A source is an interrupt record of the image table whose number the chip
//! layer maps to a line; its bit is the bit of its record, as for the masks of the kernel core.

use hs_sophron_task::{IrqMask, irq_bit};
#[cfg(hax)]
use hs_sophron_task::{MAX_INTERRUPTS, irq_has_bit};

/// The pending sources of one line: bit `n` is set when source `n` of the line is pending. A line
/// has at most 32 sources.
pub type Sources = u32;

/// One interrupt record of the image table, as the decisions of this module need it: its number,
/// and the line and the bit of the source when the number is a source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    /// The interrupt number of the record.
    pub irq: u8,
    /// The line and the source bit of the record, or `None` for an interrupt line.
    pub source: Option<(u8, u8)>,
}

/// What the shim core does on a trap of a divided line: the records whose events it gives the kernel
/// core, and the records that it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Delivery {
    /// Bit `n` set: give the kernel core the event of record `n`, in the order of the records.
    pub give: IrqMask,
    /// Bit `n` set: record `n` is pending and masked; the shim core holds it.
    pub held: IrqMask,
}

/// Gives the bit of record `index`, or 0 for an index not below the interrupt capacity.
fn bit(index: usize) -> IrqMask {
    irq_bit(index)
}

/// Decides the delivery of the pending sources `pending` of line `line` (SPH-SHIM-048,
/// SPH-SHIM-049). `masked` holds the masks of the last outcome and `held` the records that the shim
/// core holds. A pending source that no record names gives nothing. The result names records of the
/// image table and holds no bit of `pending`, so the notification bits of a doorbell post come from
/// the record of the receiving core and not from the sender (SPH-MC-015).
/// @relation(SPH-MC-015, SPH-SHIM-048, SPH-SHIM-049, scope=function, role=Implements)
///
/// The loop runs over an index, so that hax extracts it and F\* proves the delivery for a list of
/// records of every length (SPH-PROC-060).
#[cfg_attr(hax, hax_lib::ensures(|result| hax_lib::forall(|index: usize| hax_lib::implies(
    index < MAX_INTERRUPTS,
    delivered(records, line, pending, masked, held, &result, index),
))))]
pub fn deliver(
    records: &[Record],
    line: u8,
    pending: Sources,
    masked: IrqMask,
    held: IrqMask,
) -> Delivery {
    let mut give = 0;
    let mut kept = held;
    for index in 0..records.len() {
        #[cfg(hax)]
        hax_lib::loop_invariant!(|index: usize| hax_lib::forall(|at: usize| hax_lib::implies(
            at < MAX_INTERRUPTS,
            delivered_below(records, line, pending, masked, held, give, kept, at, index),
        )));
        let Some(record) = records.get(index) else {
            continue;
        };
        if !raises(record, line, pending) {
            continue;
        }
        if masked & bit(index) != 0 {
            kept |= bit(index);
        } else {
            give |= bit(index);
        }
    }
    Delivery { give, held: kept }
}

/// Tells whether `record` is a source of line `line` whose bit `pending` holds. A source bit of 32
/// or more is not in `pending`.
///
/// The function compares the source bit with the width of `pending`, and does not call
/// `checked_shl`, because the F\* library of the hax pin gives no model of `checked_shl`
/// (SPH-PROC-060).
fn raises(record: &Record, line: u8, pending: Sources) -> bool {
    let Some((record_line, source)) = record.source else {
        return false;
    };
    if record_line != line || source >= 32 {
        return false;
    }
    (1_u32 << source) & pending != 0
}

/// Tells whether the delivery obeys SPH-PROC-060 for record `index` (SPH-SHIM-048, SPH-SHIM-049):
/// the record is not given when it is masked; a record that was held stays held; a new record is
/// given or held only when it is a raised source of the line; and a new record is not both given
/// and held.
#[cfg(hax)]
fn delivered(
    records: &[Record],
    line: u8,
    pending: Sources,
    masked: IrqMask,
    held: IrqMask,
    result: &Delivery,
    index: usize,
) -> bool {
    delivered_below(
        records,
        line,
        pending,
        masked,
        held,
        result.give,
        result.held,
        index,
        records.len(),
    )
}

/// Tells whether the masks `give` and `kept` obey the rules of [`delivered`] for record `index`,
/// when the loop has looked at the records below `done` (SPH-PROC-060).
#[cfg(hax)]
#[allow(
    clippy::too_many_arguments,
    reason = "the loop invariant of the F* proof names each input"
)]
fn delivered_below(
    records: &[Record],
    line: u8,
    pending: Sources,
    masked: IrqMask,
    held: IrqMask,
    give: IrqMask,
    kept: IrqMask,
    index: usize,
    done: usize,
) -> bool {
    let given = irq_has_bit(give, index);
    let now_held = irq_has_bit(kept, index);
    let was_held = irq_has_bit(held, index);
    let raised = index < done && raised_at(records, line, pending, index);
    let new = (given || now_held) && !was_held;
    let unmasked = !(given && irq_has_bit(masked, index));
    let kept_held = !was_held || now_held;
    let new_raised = !new || raised;
    let one_of = !(given && now_held && !was_held);
    unmasked && kept_held && new_raised && one_of
}

/// Tells whether record `index` of `records` is a raised source of line `line` (SPH-PROC-060).
#[cfg(hax)]
fn raised_at(records: &[Record], line: u8, pending: Sources, index: usize) -> bool {
    let Some(record) = records.get(index) else {
        return false;
    };
    raises(record, line, pending)
}

/// Gives the held records after a restart clears the records `owned` of the restarted task
/// (SPH-SHIM-055). `pending` holds the sources of line `line` that the chip layer read and cleared
/// for the clear, or 0 when the clear read no line. A held record of the task is dropped. Each other
/// record that the read raised is held, so that the clear loses no event of another task; the shim
/// core gives it after the outcome when it is not masked.
pub fn held_after_clear(
    records: &[Record],
    line: u8,
    pending: Sources,
    owned: IrqMask,
    held: IrqMask,
) -> IrqMask {
    let raised = deliver(records, line, pending, IrqMask::MAX, held);
    raised.held & !owned
}

/// Gives the held records that the masks `masked` of an outcome unmask: the shim core gives their
/// events, and holds the rest (SPH-SHIM-049).
pub fn released(held: IrqMask, masked: IrqMask) -> IrqMask {
    held & !masked
}

/// Tells whether interrupt line `line` is enabled for the masks `masked`: a line that no record
/// divides follows its own record; a divided line is enabled while one of its sources is not masked
/// (SPH-SHIM-023).
pub fn line_enabled(records: &[Record], line: u8, masked: IrqMask) -> bool {
    for (index, record) in records.iter().enumerate() {
        let of_line = if let Some((record_line, _)) = record.source {
            record_line == line
        } else {
            record.irq == line
        };
        if of_line && masked & bit(index) == 0 {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests;

#[cfg(kani)]
mod proofs;
