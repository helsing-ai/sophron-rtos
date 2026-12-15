// @relation(DEMO-U5-IOT-001, DEMO-U5-IOT-007, DEMO-U5-IOT-009, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The library of the demonstration systems on the B-U585I-IOT02A: the values that the safety tasks
//! give to the console through cells, the health word of the sensor task, the decision of when the
//! sensor task reads a part, and the console lines of the values and of the bus scan.
//!
//! Each function is pure, so the host tests cover it; the task binaries call it.
#![cfg_attr(not(test), no_std)]
// Tests are allowed to panic: that is how they report.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

pub mod health;
pub mod line;
pub mod outcome;
pub mod pace;
pub mod report;
pub mod samples;
pub mod shared;
