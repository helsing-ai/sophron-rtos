// @relation(SPH-DRV-DWC2-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The endpoints that the device allocates, the plan of the FIFO RAM, and the buffer of each OUT
//! endpoint.

use usb_device::endpoint::EndpointType;

/// The largest number of endpoints of each direction that the driver keeps, endpoint 0 included.
pub const MAX_ENDPOINTS: usize = 16;
/// The largest packet at full speed, in bytes.
pub const MAX_PACKET: usize = 64;
/// The receive FIFO in words: the SETUP packets, one largest packet with its status, and the status
/// of each OUT endpoint (RM0433, the receive FIFO minimum of the device).
pub const RX_FIFO_WORDS: u32 = 13 + (MAX_PACKET as u32 / 4 + 1) + 2 * MAX_ENDPOINTS as u32 + 1;
/// The smallest transmit FIFO of IN endpoint 0, in words.
pub const MIN_TX0_WORDS: u32 = 16;

/// One allocated endpoint of one direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// The type.
    pub kind: EndpointType,
    /// The largest packet, in bytes.
    pub max_packet: u16,
}

/// The endpoints of one direction, by number.
#[derive(Clone, Copy, Debug)]
pub struct Endpoints {
    slots: [Option<Endpoint>; MAX_ENDPOINTS],
}

impl Endpoints {
    /// No endpoint.
    pub const EMPTY: Endpoints = Endpoints {
        slots: [None; MAX_ENDPOINTS],
    };

    /// Gives endpoint `number`.
    pub fn get(&self, number: usize) -> Option<Endpoint> {
        self.slots.get(number).copied().flatten()
    }

    /// Records endpoint `number`.
    pub fn set(&mut self, number: usize, endpoint: Endpoint) {
        if let Some(slot) = self.slots.get_mut(number) {
            *slot = Some(endpoint);
        }
    }

    /// Gives the lowest free number from 1 below `count`, or `None`.
    #[allow(
        clippy::manual_find,
        reason = "HA-NO-HIDDEN-DECISION: `find` would take a closure that decides"
    )]
    pub fn free(&self, count: usize) -> Option<usize> {
        for number in 1..count.min(MAX_ENDPOINTS) {
            if self.get(number).is_none() {
                return Some(number);
            }
        }
        None
    }
}

/// The transmit FIFO of each IN endpoint: its start address and its depth, in words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FifoPlan {
    /// The start address and the depth of the FIFO of each IN endpoint, by number.
    pub tx: [(u32, u32); MAX_ENDPOINTS],
}

/// Plans the FIFO RAM of `ram_words` words: the receive FIFO first, then a transmit FIFO for each
/// allocated IN endpoint. The space after the receive FIFO is shared equally, with at least the
/// largest packet of each endpoint. Gives `None` when the plan does not fit.
pub fn plan(ram_words: u32, inputs: &Endpoints) -> Option<FifoPlan> {
    let mut count = 0u32;
    for number in 0..MAX_ENDPOINTS {
        if inputs.get(number).is_some() || number == 0 {
            count = count.saturating_add(1);
        }
    }
    let space = ram_words.checked_sub(RX_FIFO_WORDS)?;
    let share = space.checked_div(count)?;
    let mut tx = [(0, 0); MAX_ENDPOINTS];
    let mut start = RX_FIFO_WORDS;
    for number in 0..MAX_ENDPOINTS {
        let endpoint = inputs.get(number);
        if endpoint.is_none() && number != 0 {
            continue;
        }
        let Some(slot) = tx.get_mut(number) else {
            continue;
        };
        let packet = endpoint.map_or(MAX_PACKET as u32, |found| u32::from(found.max_packet));
        let least = (packet / 4).max(MIN_TX0_WORDS);
        if share < least {
            return None;
        }
        *slot = (start, share);
        start = start.saturating_add(share);
    }
    Some(FifoPlan { tx })
}

/// What one OUT endpoint holds for the stack to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// No packet.
    Empty,
    /// An OUT data packet of this many bytes.
    Data(usize),
    /// A SETUP packet of eight bytes.
    Setup,
}

/// The packet that one OUT endpoint holds.
#[derive(Clone, Copy, Debug)]
pub struct Buffer {
    /// What the buffer holds.
    pub held: Held,
    /// The bytes of the packet.
    pub bytes: [u8; MAX_PACKET],
}

impl Buffer {
    /// An empty buffer.
    pub const EMPTY: Buffer = Buffer {
        held: Held::Empty,
        bytes: [0; MAX_PACKET],
    };
}

#[cfg(test)]
mod tests;
