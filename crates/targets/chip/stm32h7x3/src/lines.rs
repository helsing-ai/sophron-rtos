// @relation(SPH-CHIP-H7-011, SPH-BLD-021, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The external interrupt lines of the STM32H7x3 (SPH-CHIP-H7-011): the setting of each line, which the
//! kernel build checks in a constant, and the register values that set and clear it. Each value is
//! from RM0433, sections 12.3 and 20.6.

/// The interrupts of the external interrupt lines: lines 0 to 4 each have their own, lines 5 to 9
/// share one, and lines 10 to 15 share one (RM0433 Table 147).
const LINE_IRQS: [u8; 16] = [6, 7, 8, 9, 10, 23, 23, 23, 23, 23, 40, 40, 40, 40, 40, 40];

/// The edges of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// The rising edge.
    Rising,
    /// The falling edge.
    Falling,
    /// Both edges.
    Both,
}

/// One external interrupt line that a task owns, as the chip layer sets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InterruptLine {
    /// The line, 0 to 15: the pin number of its port.
    pub line: u8,
    /// The port, 0 for GPIOA to 10 for GPIOK.
    pub port: u8,
    /// The edges that set the pending state.
    pub edge: Edge,
    /// The interrupt of the line.
    pub irq: u8,
}

use crate::pins::{port_of, wide};

const fn same(first: &[u8], second: &[u8]) -> bool {
    let mut first = first;
    let mut second = second;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one byte of `first`.
    while let Some((byte, rest)) = first.split_first() {
        let Some((other, other_rest)) = second.split_first() else {
            return false;
        };
        if *byte != *other {
            return false;
        }
        first = rest;
        second = other_rest;
    }
    second.is_empty()
}

const fn edge_of(name: &str) -> Option<Edge> {
    let bytes = name.as_bytes();
    if same(bytes, b"rising") {
        return Some(Edge::Rising);
    }
    if same(bytes, b"falling") {
        return Some(Edge::Falling);
    }
    if same(bytes, b"both") {
        return Some(Edge::Both);
    }
    None
}

/// Gives the setting of a line of the board declaration, or `None` when the chip layer does not
/// support it: another controller than `exti`, a pin above 15, or an interrupt that is not the
/// interrupt of the line. The line of a pin is its number. The kernel build evaluates it in a
/// constant for each line of the manifest (SPH-BLD-021).
pub const fn interrupt_line(
    controller: &str,
    port: &str,
    pin: u8,
    edge: &str,
    irq: u8,
) -> Option<InterruptLine> {
    if !same(controller.as_bytes(), b"exti") {
        return None;
    }
    let line = pin;
    let Some(port) = port_of(port) else {
        return None;
    };
    let Some(edge) = edge_of(edge) else {
        return None;
    };
    // The table has 16 entries: a line above 15 has no interrupt.
    let mut expected = None;
    let mut rest = LINE_IRQS.as_slice();
    let mut index: u8 = 0;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one entry of `LINE_IRQS`.
    while let Some((candidate, tail)) = rest.split_first() {
        if index == line {
            expected = Some(*candidate);
        }
        index = index.saturating_add(1);
        rest = tail;
    }
    let Some(expected) = expected else {
        return None;
    };
    if expected != irq {
        return None;
    }
    Some(InterruptLine {
        line,
        port,
        edge,
        irq,
    })
}

/// The register of SYSCFG_EXTICR1 to EXTICR4 that selects the port of a line, as its index 0 to 3,
/// with the shift of its four-bit field. Each register holds four lines: line 15 is in EXTICR4.
pub fn port_selection(line: u8) -> (usize, u32) {
    let line = line & 0xF;
    let index = usize::from(line >> 2);
    let shift = wide(line & 3) << 2;
    (index, shift)
}

/// The bit of a line in the edge, mask and pending registers of EXTI.
pub const fn line_bit(line: u8) -> u32 {
    let Some(bit) = 1_u32.checked_shl(wide(line)) else {
        return 0;
    };
    bit
}

/// Tells whether `irq` is the interrupt of a line in `lines`: only such an interrupt has pending
/// state in EXTI to clear (SPH-SHIM-027).
pub const fn is_line_irq(lines: &[InterruptLine], irq: u8) -> bool {
    let mut rest = lines;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one line of `lines`.
    while let Some((line, tail)) = rest.split_first() {
        if line.irq == irq {
            return true;
        }
        rest = tail;
    }
    false
}

#[cfg(test)]
mod tests;
