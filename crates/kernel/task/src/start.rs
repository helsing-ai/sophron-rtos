// @relation(SPH-PORT-017, SPH-SHIM-028, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The kind of a start of a task (SPH-PORT-017).

/// Whether this start of a task is the first start after boot or a restart by the supervisor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// The first start after boot.
    Boot,
    /// A restart by the supervisor.
    Restart,
}

impl Start {
    /// The word that the architecture layer puts in the first argument register (SPH-ARCH-V7M-007,
    /// SPH-ARCH-V8M-008): zero for the first start, one for a restart.
    pub const fn word(self) -> u32 {
        if let Start::Restart = self {
            return 1;
        }
        0
    }

    /// The start kind of a first-argument word. Each word but one is the first start, so a corrupt
    /// word never makes a task take over a state that it did not leave.
    pub const fn of_word(word: u32) -> Start {
        if word == 1 {
            return Start::Restart;
        }
        Start::Boot
    }
}
