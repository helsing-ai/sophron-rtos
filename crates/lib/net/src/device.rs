// @relation(SPH-LIB-NET-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The smoltcp `phy::Device` over a frame device (SPH-LIB-NET-002).
//!
//! smoltcp lends a receive token and a transmit token at the same time, so that the interface can
//! answer a frame while it holds it. The two parts of a frame device give the two tokens as two
//! disjoint borrows, with no run-time borrow check.

use crate::{FrameDevice, MAX_FRAME, Receive, Transmit};
use smoltcp::phy::{self, DeviceCapabilities, Medium};
use smoltcp::time::Instant;

/// The smoltcp device over the frame device `D`.
pub struct SmoltcpDevice<D: FrameDevice> {
    frames: D,
    /// The buffer of a frame that a transmit token cannot send. The device lends a transmit token
    /// only when the transmit part has a free buffer, and the token holds the only borrow of the
    /// transmit part until it is used, so this buffer takes no frame from a correct frame device. It gives smoltcp the
    /// bytes that it asks for, so that no path of the token panics.
    discard: [u8; MAX_FRAME],
    /// The number of frames that went to `discard`.
    lost: u32,
}

impl<D: FrameDevice> SmoltcpDevice<D> {
    /// Gives the smoltcp device over `frames`.
    pub fn new(frames: D) -> SmoltcpDevice<D> {
        SmoltcpDevice {
            frames,
            discard: [0; MAX_FRAME],
            lost: 0,
        }
    }

    /// Gives access to the frame device, for example to read its status between two polls.
    pub fn frames(&mut self) -> &mut D {
        &mut self.frames
    }

    /// Gives the number of frames that a transmit token could not send.
    pub fn lost(&self) -> u32 {
        self.lost
    }
}

/// The receive token: the receive part of the frame device.
pub struct RxToken<'a, R: Receive>(&'a mut R);

/// The transmit token: the transmit part of the frame device, and the discard buffer.
pub struct TxToken<'a, T: Transmit> {
    tx: &'a mut T,
    discard: &'a mut [u8; MAX_FRAME],
    lost: &'a mut u32,
}

impl<R: Receive> phy::RxToken for RxToken<'_, R> {
    fn consume<V, F: FnOnce(&[u8]) -> V>(self, f: F) -> V {
        // The device lends the token only when it holds a frame. With no frame, smoltcp reads an
        // empty frame, which it drops as too short.
        match self.0.receive(f) {
            Ok(value) => value,
            Err(f) => f(&[]),
        }
    }
}

impl<T: Transmit> phy::TxToken for TxToken<'_, T> {
    fn consume<V, F: FnOnce(&mut [u8]) -> V>(self, len: usize, f: F) -> V {
        match self.tx.send(len, f) {
            Ok(value) => value,
            Err(f) => {
                *self.lost = self.lost.wrapping_add(1);
                let end = len.min(MAX_FRAME);
                f(self.discard.get_mut(..end).unwrap_or(&mut []))
            }
        }
    }
}

impl<D: FrameDevice> phy::Device for SmoltcpDevice<D> {
    type RxToken<'a>
        = RxToken<'a, D::Rx>
    where
        Self: 'a;
    type TxToken<'a>
        = TxToken<'a, D::Tx>
    where
        Self: 'a;

    fn receive(&mut self, _now: Instant) -> Option<(Self::RxToken<'_>, Self::TxToken<'_>)> {
        let (rx, tx) = self.frames.parts();
        // A received frame waits in its ring while each transmit buffer is in use, so that its
        // answer does not go to the discard buffer.
        if !rx.has_frame() || !tx.can_send() {
            return None;
        }
        let token = TxToken {
            tx,
            discard: &mut self.discard,
            lost: &mut self.lost,
        };
        Some((RxToken(rx), token))
    }

    fn transmit(&mut self, _now: Instant) -> Option<Self::TxToken<'_>> {
        let (_, tx) = self.frames.parts();
        if !tx.can_send() {
            return None;
        }
        Some(TxToken {
            tx,
            discard: &mut self.discard,
            lost: &mut self.lost,
        })
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut capabilities = DeviceCapabilities::default();
        capabilities.medium = Medium::Ethernet;
        capabilities.max_transmission_unit = MAX_FRAME;
        capabilities.max_burst_size = Some(1);
        capabilities
    }
}

#[cfg(test)]
mod tests;
