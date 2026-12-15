// @relation(SPH-CHIP-U5-014, SPH-BLD-021, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The external interrupt lines of the STM32U5 (SPH-CHIP-U5-014): the setting of each line, which
//! the kernel build checks in a constant, and the register values that set and clear it. Each value
//! is from RM0456, chapter 23 and table 186.

/// The interrupt of line 0. Each of lines 0 to 15 has its own interrupt, in the order of the lines
/// (RM0456, table 186).
const LINE0_IRQ: u8 = 11;
/// The number of lines that a GPIO pin can drive.
const LINES: u8 = 16;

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
    /// The port, 0 for GPIOA to 8 for GPIOI.
    pub port: u8,
    /// The edges that set the pending state.
    pub edge: Edge,
    /// The interrupt of the line.
    pub irq: u8,
}

use crate::pins::{port_of, wide};
use hs_sophron_shim_core::same_name;

const fn edge_of(name: &str) -> Option<Edge> {
    if same_name(name, "rising") {
        return Some(Edge::Rising);
    }
    if same_name(name, "falling") {
        return Some(Edge::Falling);
    }
    if same_name(name, "both") {
        return Some(Edge::Both);
    }
    None
}

/// Gives the interrupt of line `line`, or `None` for a line above 15.
pub const fn line_irq(line: u8) -> Option<u8> {
    if line >= LINES {
        return None;
    }
    Some(LINE0_IRQ.saturating_add(line))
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
    if !same_name(controller, "exti") {
        return None;
    }
    let line = pin;
    let Some(port) = port_of(port) else {
        return None;
    };
    let Some(edge) = edge_of(edge) else {
        return None;
    };
    let Some(expected) = line_irq(line) else {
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

/// The register of EXTI_EXTICR1 to EXTICR4 that selects the port of a line, as its index 0 to 3,
/// with the shift of its eight-bit field. Each register holds four lines: line 15 is in EXTICR4
/// (RM0456, section 23.6.8).
pub fn port_selection(line: u8) -> (usize, u32) {
    let line = line & 0xF;
    let index = usize::from(line >> 2);
    let shift = wide(line & 3) << 3;
    (index, shift)
}

/// The bit of a line in the edge, pending, privilege and mask registers of EXTI.
pub const fn line_bit(line: u8) -> u32 {
    let Some(bit) = 1_u32.checked_shl(wide(line)) else {
        return 0;
    };
    bit
}

/// Tells whether `edge` sets the pending state on a rising edge.
pub fn rises(edge: Edge) -> bool {
    edge != Edge::Falling
}

/// Tells whether `edge` sets the pending state on a falling edge.
pub fn falls(edge: Edge) -> bool {
    edge != Edge::Rising
}

/// Gives the pending bits of the lines of `lines` on interrupt `irq`, which the chip layer clears
/// in EXTI_RPR1 and EXTI_FPR1, and no other bit (SPH-CHIP-U5-014). Each line has its own interrupt,
/// so the bits name one line.
pub const fn pending_bits(lines: &[InterruptLine], irq: u8) -> u32 {
    let mut bits = 0;
    let mut rest = lines;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one line of `lines`.
    while let Some((line, tail)) = rest.split_first() {
        if line.irq == irq {
            bits |= line_bit(line.line);
        }
        rest = tail;
    }
    bits
}

#[cfg(test)]
mod tests;
