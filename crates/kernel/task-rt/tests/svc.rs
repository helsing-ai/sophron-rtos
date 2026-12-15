// @relation(SPH-ARCH-V7M-002, SPH-TGT-010, SPH-SHIM-031, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the task runtime on the host: the buffer spans and the memory set-up.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_task::MAX_PAYLOAD;
use hs_sophron_task_rt::{Section, initialise, span_of, span_of_mut};

/// @relation(SPH-ARCH-V7M-002, SPH-KRN-070, SPH-SHIM-031, scope=function, role=Verifies)
#[test]
fn oversized_buffer_gives_a_length_that_the_kernel_refuses() {
    let fits = [0u8; MAX_PAYLOAD];
    assert_eq!(usize::from(span_of(&fits).len), MAX_PAYLOAD);
    let oversized = [0u8; MAX_PAYLOAD + 1];
    assert_eq!(span_of(&oversized).len, u16::MAX);
    let mut inbox = [0u8; 4];
    assert_eq!(span_of_mut(&mut inbox).len, 4);
}

/// @relation(SPH-TGT-010, scope=function, role=Verifies)
#[test]
fn initialise_copies_data_and_zeroes_bss() {
    let initial = [1u32, 2, 3];
    let mut data = [0u32; 3];
    let mut bss = [7u32; 2];
    let data_section = Section {
        start: data.as_mut_ptr(),
        end: data.as_mut_ptr().wrapping_add(3),
        load: initial.as_ptr(),
    };
    let bss_section = Section {
        start: bss.as_mut_ptr(),
        end: bss.as_mut_ptr().wrapping_add(2),
        load: core::ptr::null(),
    };
    initialise(&data_section, &bss_section);
    assert_eq!(data, [1, 2, 3]);
    assert_eq!(bss, [0, 0]);
}
