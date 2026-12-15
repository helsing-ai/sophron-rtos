// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The notification bits between the tasks of the NUCLEO-H753ZI demonstration that the manifest does
//! not give.

/// The bit that the button task posts to the blink task after it writes a new level of B1 into the
/// b1 cell (DEMO-NUCLEO-H7-005). The timer of the blink task is bit 0.
pub const BUTTON_BIT: u32 = 1 << 1;
