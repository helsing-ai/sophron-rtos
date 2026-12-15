// @relation(DEMO-QEMU-006, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// The parts that each task of the QEMU scenario system shares (DEMO-QEMU-006). Each task binary
// includes this file inside its `image` module, after the declarations of the system.
//
// The scenario runs in rounds. Each task arms its timer for the start of the next round, so the
// timers of each task expire at one time. In each round the supervisor wakes after the clients sent
// their requests, and `server` wakes after the supervisor, so that the requests wait in its queue.

/// The items of the scenario. Each task uses part of them.
#[allow(
    dead_code,
    reason = "each task of the scenario uses part of the shared items"
)]
mod scenario {
    /// The time between two rounds. Each task starts before the end of the first round: the boot
    /// check of the image CRCs of 32 tasks takes about 70 ms of emulated time (SPH-SHIM-058).
    pub(super) const ROUND_US: u64 = 200_000;

    /// The offset in a round at which the supervisor wakes.
    pub(super) const SUPERVISOR_US: u64 = 20_000;

    /// The offset in a round at which `server` takes the queued requests.
    pub(super) const SERVER_US: u64 = 40_000;

    /// The round in which `server` restarts with each client waiting for it.
    pub(super) const RESTART_ROUND: u64 = 2;

    /// The round in which tasks fault.
    pub(super) const FAULT_ROUND: u64 = 3;

    /// The round at whose start the supervisor ends the run with the safe state.
    pub(super) const LAST_ROUND: u64 = 4;

    /// The notification bit that the supervisor posts to `poked`.
    pub(super) const SUPERVISOR_BIT: u32 = 1 << 4;

    /// The notification bit that `poker` posts to `poked`.
    pub(super) const POKER_BIT: u32 = 1 << 5;

    /// The request of 128 bytes, the largest payload. It is in the code region of the task, which grants
    /// read access, so it uses no stack.
    pub(super) static REQUEST: [u8; hs_sophron_task::MAX_PAYLOAD] =
        [0x5a; hs_sophron_task::MAX_PAYLOAD];

    /// Gives the round that holds `now_us`.
    pub(super) fn round_of(now_us: u64) -> u64 {
        now_us.checked_div(ROUND_US).unwrap_or(0)
    }

    /// Gives the start of the round after `now_us`.
    pub(super) fn next_round(now_us: u64) -> u64 {
        round_of(now_us).saturating_add(1).saturating_mul(ROUND_US)
    }

    /// Waits until the timer posts its bit, and gives the round.
    pub(super) fn wait_for_round<S: hs_sophron_task::Sys>(
        sys: &S,
        timer: &mut hs_sophron_task::Timer<S>,
        offset_us: u64,
    ) -> u64 {
        timer.arm(next_round(sys.now_us()).saturating_add(offset_us));
        // HA-ALLOW(HA-BOUNDED-LOOP): each iteration waits in a receive; the timer bit ends it.
        while !has_bit(sys.recv(timer.bit(), false), timer.bit()) {}
        round_of(sys.now_us())
    }

    /// Tells whether a receive returned the notification bit `bit`.
    pub(super) fn has_bit(received: hs_sophron_task::Received, bit: u32) -> bool {
        let hs_sophron_task::Received::Notified(bits) = received else {
            return false;
        };
        bits & bit != 0
    }

    /// Sends the request of 128 bytes to `server` and waits for a reply of up to 128 bytes. A server
    /// that faults or restarts ends the wait.
    pub(super) fn echo<S: hs_sophron_task::Sys>(sys: &S) {
        let mut reply = [0_u8; hs_sophron_task::MAX_PAYLOAD];
        let _ = sys.send(super::ids::SERVER, 1, &REQUEST, &mut reply);
    }

    /// Executes one floating-point instruction on a hard-float machine, so that the context of the
    /// task holds the floating-point state and each trap saves and restores it.
    pub(super) fn use_fpu() {
        #[cfg(target_abi = "eabihf")]
        // SAFETY: the instruction writes s0 only, which the clobber names.
        unsafe {
            core::arch::asm!("vmov.f32 s0, #1.0", out("s0") _, options(nomem, nostack));
        }
    }
}
use scenario::*;
