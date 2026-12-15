// @relation(SPH-BLD-006, SPH-BLD-007, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron target check image.
//!
//! A `thumbv7em-none-eabihf` executable that holds the image table and the cells at the addresses
//! of the region plan. It holds no kernel shim yet, so its reset handler only stops.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(
    missing_docs,
    clippy::panic,
    reason = "Baseline profile check image; generated code has its own documentation"
)]

/// The generated start code: the image table, the cells and the task handles.
#[allow(dead_code, reason = "generated declarations for the whole manifest")]
mod generated {
    include!(concat!(env!("OUT_DIR"), "/sophron_generated.rs"));
}

/// The task entry functions that the manifest names. The image holds no shim, so none runs.
#[allow(
    dead_code,
    reason = "named by the manifest; no shim calls them in the check image"
)]
mod tasks {}

/// The reset handler. It keeps the table and the cells in the link, then stops.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
#[unsafe(link_section = ".text.sophron_reset")]
pub extern "C" fn sophron_reset() -> ! {
    let _ = core::hint::black_box(&generated::SOPHRON_TABLE);
    let _ = core::hint::black_box(&generated::SOPHRON_CELL_READING);
    let _ = core::hint::black_box(&generated::SOPHRON_CELL_STREAM);
    // HA-ALLOW(HA-BOUNDED-LOOP): the check image has no work; the reset handler stops here.
    loop {
        core::hint::spin_loop();
    }
}

/// A panic in the check image stops the processor.
#[cfg(target_os = "none")]
#[panic_handler]
fn on_panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    // HA-ALLOW(HA-BOUNDED-LOOP): a panic in the check image stops the processor.
    loop {
        core::hint::spin_loop();
    }
}

/// On the host the image only shows that it builds.
#[cfg(not(target_os = "none"))]
fn main() {}
