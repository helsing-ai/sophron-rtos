// @relation(SPH-LIB-DEV-033, SPH-PORT-089, SPH-PORT-090, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The continuous built-in test of a driver of a configured part (SPH-LIB-DEV-033).
//!
//! A driver gives facts that it reads from the part, and no policy (SPH-PORT-089, SPH-PORT-090).
//! The owning task decides what a failure means, debounces it, and reports one health word to the
//! `health` task when its manifest gives it a health policy (SPH-SUP-031). A driver whose part has
//! counters or states beyond its configuration, such as the error counters of a CAN controller, can
//! give them through a function of its own as well.

/// The check that a configured part still holds the configuration that its driver wrote.
///
/// `health` reads registers of the part only. It writes nothing, changes no state of the part and
/// does not wait, so the owning task can call it between two other operations. It reports a
/// failure when the configuration of the part is not the configuration that the driver wrote, for
/// example after a reset of the part.
pub trait Health {
    /// The error of the check: a bus error, or a configuration that differs from the one that the
    /// driver wrote.
    type Error;

    /// Check that the part still holds the configuration that the driver wrote.
    fn health(&mut self) -> Result<(), Self::Error>;
}
