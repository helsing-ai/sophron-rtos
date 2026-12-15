// @relation(SPH-DRV-STM32H7-005, SPH-SUP-025, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Driver of the independent watchdog IWDG of the STM32H7 family, behind the watchdog interface of the
//! watchdog task (SPH-DRV-STM32H7-005, SPH-SUP-025).
//!
//! IWDG1 counts down from its reload value at the LSI frequency divided by its prescaler. It resets the
//! system at the end of the count, or when a reload comes while the count is above its window value
//! (RM0433, section 45).
//!
//! # Use
//!
//! - Implement [`Registers`] for the registers of the peripheral. A task gives the peripheral handle
//!   that its start code creates, and the host tests give a model of the registers.
//! - Create an [`Iwdg`] with the registers.
//! - Use it as the `Watchdog` of the `hs-sophron-watchdog` crate. `arm` starts the counter with a
//!   timeout and an earliest service time. `service` reloads the counter.
//! - Call [`setting`] to compute the prescaler, the reload value and the window for a timeout without
//!   a register access. The computation uses the nominal LSI frequency.
//!
//! A timeout that the counter cannot hold gets the longest setting.
//!
//! # Features
//!
//! - `task`: implements [`Registers`] for the peripheral handle of the `hs-sophron-task-rt` crate
//!   (SPH-PORT-042).
//!
//! # Example
//!
//! Compute the setting of a half-second timeout with no window, and arm the watchdog on a model of
//! the registers.
//!
//! ```rust
//! use hs_sophron_stm32h7_iwdg::{Iwdg, KEY_START, KR, Registers, setting};
//! use hs_sophron_watchdog::Watchdog;
//!
//! #[derive(Default)]
//! struct Model {
//!     writes: Vec<(u32, u32)>,
//! }
//!
//! impl Registers for Model {
//!     fn read(&mut self, _offset: u32) -> u32 {
//!         // The update flags are clear.
//!         0
//!     }
//!     fn write(&mut self, offset: u32, value: u32) {
//!         self.writes.push((offset, value));
//!     }
//! }
//!
//! let chosen = setting(500_000, 0);
//! assert_eq!(chosen.map(|s| (s.prescaler, s.reload)), Some((0, 3999)));
//!
//! let mut watchdog = Iwdg::new(Model::default());
//! watchdog.arm(500_000, 0);
//! watchdog.service();
//! let model = watchdog.release();
//! assert_eq!(model.writes.first(), Some(&(KR, KEY_START)));
//! ```
//!
//! # Requirements
//!
//! SPH-DRV-STM32H7-005 and SPH-SUP-025.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::float_arithmetic,
    clippy::integer_division,
    clippy::large_stack_arrays,
    clippy::mem_forget,
    clippy::string_slice
)]

use hs_sophron_watchdog::Watchdog;

/// The offset of IWDG_KR, the key register.
pub const KR: u32 = 0x00;
/// The offset of IWDG_PR, the prescaler register.
pub const PR: u32 = 0x04;
/// The offset of IWDG_RLR, the reload register.
pub const RLR: u32 = 0x08;
/// The offset of IWDG_SR, the status register.
pub const SR: u32 = 0x0C;
/// The offset of IWDG_WINR, the window register.
pub const WINR: u32 = 0x10;
/// The key that starts the watchdog.
pub const KEY_START: u32 = 0xCCCC;
/// The key that permits a write of IWDG_PR, IWDG_RLR and IWDG_WINR.
pub const KEY_ACCESS: u32 = 0x5555;
/// The key that reloads the counter.
pub const KEY_RELOAD: u32 = 0xAAAA;
/// The nominal LSI frequency in hertz.
const LSI_HZ: u64 = 32_000;
/// The largest reload value: the counter has 12 bits.
const MAX_RELOAD: u64 = 0xFFF;
/// The window value that permits each reload.
const NO_WINDOW: u32 = 0xFFF;
/// The largest prescaler value: a divider of 256.
const MAX_PRESCALER: u32 = 6;
/// The largest number of status reads in a wait for an update. The update takes a few LSI periods.
const MAX_POLLS: u32 = 100_000;

/// The access to the registers of one IWDG, at offsets from its base.
pub trait Registers {
    /// Reads the word register at `offset`.
    fn read(&mut self, offset: u32) -> u32;
    /// Writes the word register at `offset`.
    fn write(&mut self, offset: u32, value: u32);
}

/// The values of the prescaler, reload and window registers for one timeout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting {
    /// The value of IWDG_PR: a divider of 4 shifted left by this value.
    pub prescaler: u32,
    /// The value of IWDG_RLR.
    pub reload: u32,
    /// The value of IWDG_WINR.
    pub window: u32,
}

/// The longest setting: a divider of 256 and the full reload, about 32.8 s, with no window.
const LONGEST: Setting = Setting {
    prescaler: MAX_PRESCALER,
    reload: 0xFFF,
    window: NO_WINDOW,
};

/// Gives the setting for a reset `timeout_us` after a reload, with no reload permitted earlier than
/// `earliest_us` after the previous one: the smallest prescaler whose count holds the timeout. The
/// count rounds down, so the watchdog resets no later than `timeout_us`. Gives `None` when no
/// setting holds the timeout, or when the earliest service is not before it.
pub fn setting(timeout_us: u32, earliest_us: u32) -> Option<Setting> {
    let ticks = ticks_of(timeout_us);
    for prescaler in 0..=MAX_PRESCALER {
        let divider = 4_u64.checked_shl(prescaler).unwrap_or(u64::MAX);
        let capacity = divider.saturating_mul(MAX_RELOAD.saturating_add(1));
        let counts = ticks.checked_div(divider).unwrap_or(0);
        if counts >= 1 && ticks <= capacity {
            return windowed(prescaler, divider, counts, earliest_us);
        }
    }
    None
}

/// The LSI periods in `microseconds`.
fn ticks_of(microseconds: u32) -> u64 {
    u64::from(microseconds)
        .saturating_mul(LSI_HZ)
        .checked_div(1_000_000)
        .unwrap_or(0)
}

/// Gives the setting of a prescaler with `counts` counts, and the window of `earliest_us`.
fn windowed(prescaler: u32, divider: u64, counts: u64, earliest_us: u32) -> Option<Setting> {
    let reload = counts.saturating_sub(1);
    let Ok(reload_value) = u32::try_from(reload) else {
        return None;
    };
    let mut window = NO_WINDOW;
    if earliest_us > 0 {
        let early = ticks_of(earliest_us).checked_div(divider).unwrap_or(0);
        let Some(left) = reload.checked_sub(early) else {
            return None;
        };
        let Ok(left) = u32::try_from(left) else {
            return None;
        };
        if left == 0 {
            return None;
        }
        window = left;
    }
    Some(Setting {
        prescaler,
        reload: reload_value,
        window,
    })
}

/// The IWDG as a hardware watchdog.
pub struct Iwdg<R: Registers> {
    registers: R,
}

impl<R: Registers> Iwdg<R> {
    /// Creates the driver of the IWDG that `registers` reaches. It makes no access before
    /// [`Watchdog::arm`].
    pub fn new(registers: R) -> Iwdg<R> {
        Iwdg { registers }
    }

    /// Gives the registers back.
    pub fn release(self) -> R {
        self.registers
    }

    /// Waits until the prescaler, reload and window updates are complete, for at most
    /// [`MAX_POLLS`] reads.
    fn wait_updated(&mut self) {
        for _ in 0..MAX_POLLS {
            if self.registers.read(SR) == 0 {
                return;
            }
        }
    }
}

impl<R: Registers> Watchdog for Iwdg<R> {
    /// Starts IWDG1 with the setting of `timeout_us` and `earliest_us`. A timeout that no setting
    /// holds starts the longest setting: a started watchdog with a longer timeout contains more
    /// faults than a watchdog that does not start. The build of a system checks its timing with
    /// [`setting`], so this case is a defect of the caller.
    fn arm(&mut self, timeout_us: u32, earliest_us: u32) {
        let Some(chosen) = setting(timeout_us, earliest_us) else {
            self.start(LONGEST);
            return;
        };
        self.start(chosen);
    }

    fn service(&mut self) {
        self.registers.write(KR, KEY_RELOAD);
    }
}

impl<R: Registers> Iwdg<R> {
    /// Starts IWDG1 with a setting, in the sequence of RM0433 section 45.3.3. The write of the
    /// window reloads the counter; without a window, the reload key does.
    fn start(&mut self, chosen: Setting) {
        self.registers.write(KR, KEY_START);
        self.registers.write(KR, KEY_ACCESS);
        self.registers.write(PR, chosen.prescaler);
        self.registers.write(RLR, chosen.reload);
        self.wait_updated();
        if chosen.window == NO_WINDOW {
            self.registers.write(KR, KEY_RELOAD);
            return;
        }
        self.registers.write(WINR, chosen.window);
    }
}

#[cfg(feature = "task")]
mod task {
    //! The register access through the peripheral handle that the start code gives a task
    //! (SPH-PORT-042).

    use crate::Registers;
    use hs_sophron_task_rt::Region;

    impl Registers for Region {
        fn read(&mut self, offset: u32) -> u32 {
            Region::read(self, offset)
        }

        fn write(&mut self, offset: u32, value: u32) {
            Region::write(self, offset, value);
        }
    }
}
