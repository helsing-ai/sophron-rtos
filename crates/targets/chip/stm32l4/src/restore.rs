// @relation(SPH-CHIP-L4-022, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The pin restore of a GPIO port on a restart of its owner (SPH-SUP-011): the chip layer puts back
//! the configuration that it gave the pins that the owner holds, and changes no pin of another task
//! (SPH-CHIP-L4-022). The values and the masks are here for the host tests; the register access is in the
//! target build only.

/// The pin configuration registers of one GPIO port, and its output data register (RM0394, section
/// 8.5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PortState {
    /// GPIOx_MODER: two bits for each pin.
    pub moder: u32,
    /// GPIOx_OTYPER: one bit for each pin.
    pub otyper: u32,
    /// GPIOx_OSPEEDR: two bits for each pin.
    pub ospeedr: u32,
    /// GPIOx_PUPDR: two bits for each pin.
    pub pupdr: u32,
    /// GPIOx_ODR: one bit for each pin.
    pub odr: u32,
    /// GPIOx_AFRL: four bits for each of pins 0 to 7.
    pub afrl: u32,
    /// GPIOx_AFRH: four bits for each of pins 8 to 15.
    pub afrh: u32,
}

/// Gives the configuration with the fields of the pins in `held` from `saved`, and the fields of
/// the other pins from `current`. The output data register keeps its current value: the level goes
/// through [`level_word`].
pub fn restored(saved: &PortState, current: &PortState, held: u16) -> PortState {
    let two = mask(held, 2, 0);
    let one = mask(held, 1, 0);
    let low = mask(held, 4, 0);
    let high = mask(held, 4, 8);
    PortState {
        moder: merge(saved.moder, current.moder, two),
        otyper: merge(saved.otyper, current.otyper, one),
        ospeedr: merge(saved.ospeedr, current.ospeedr, two),
        pupdr: merge(saved.pupdr, current.pupdr, two),
        odr: current.odr,
        afrl: merge(saved.afrl, current.afrl, low),
        afrh: merge(saved.afrh, current.afrh, high),
    }
}

/// Gives the GPIOx_BSRR word that sets the level of each pin in `held` to its level in `odr`, and
/// changes no other pin (RM0394, section 8.5.7).
pub fn level_word(odr: u32, held: u16) -> u32 {
    let held = u32::from(held);
    let set = odr & held;
    let reset = !odr & held;
    set | reset << 16
}

/// Gives the mask of the fields of `width` bits of the pins in `held`, for the pins from `first` to
/// the last pin that fits in one word.
fn mask(held: u16, width: u32, first: u32) -> u32 {
    let Some(field) = 1_u32.checked_shl(width) else {
        return 0;
    };
    let field = field.wrapping_sub(1);
    let fields = 32_u32.checked_div(width).unwrap_or(0);
    let mut bits = 0;
    let mut index = 0;
    // HA-ALLOW(HA-BOUNDED-LOOP): one pass for each field of the word.
    while index < fields {
        let pin = first.saturating_add(index);
        let is_held = pin < 16 && held.checked_shr(pin).unwrap_or(0) & 1 != 0;
        if is_held {
            bits |= field.checked_shl(index.saturating_mul(width)).unwrap_or(0);
        }
        index = index.saturating_add(1);
    }
    bits
}

/// Gives the bits of `mask` from `saved`, and the other bits from `current`.
fn merge(saved: u32, current: u32, mask: u32) -> u32 {
    (saved & mask) | (current & !mask)
}

#[cfg(test)]
mod tests;
