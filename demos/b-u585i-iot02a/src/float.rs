// @relation(DEMO-U5-IOT-005, SPH-ARCH-V8M-016, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `float` of the B-U585I-IOT02A demonstration: it shows that the trap entry saves and restores
//! the floating-point state of a task (DEMO-U5-IOT-005, SPH-ARCH-V8M-016). In each round it writes a
//! known value to each of s0 to s31, makes the system call that waits for its timer, so that the
//! other tasks run, and then compares each register with its value. The system call itself is in
//! the assembly routine, so that no compiled code between the write and the comparison uses a
//! floating-point register. The console shows one line for each round.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile demonstration task")]

/// The image; it exists for the target only.
#[cfg(target_os = "none")]
mod image {
    #[allow(
        dead_code,
        reason = "the declarations of the whole system; each task uses part"
    )]
    mod declarations {
        include!(concat!(env!("OUT_DIR"), "/declarations.rs"));
    }
    use declarations::*;
    include!(concat!(env!("OUT_DIR"), "/start_float.rs"));

    use embedded_io::Write;
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_task::{CallWords, Start, Sys, Syscall, Task, Timer, encode_call};

    /// The number of rounds.
    const ROUNDS: u32 = 10;
    /// The wait of one round: the other tasks run in it.
    const WAIT_US: u64 = 50_000;

    pub struct Float;

    impl Task for Float {
        type Handles = hs_sophron_task_rt::TaskHandles<FloatHandles, FloatPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            mut timer: Timer<S>,
            _handles: hs_sophron_task_rt::TaskHandles<FloatHandles, FloatPeripherals>,
        ) {
            let mut console = RemoteWriter::new(sys, ids::CONSOLE);
            let _ = console.write_all(b"float: s0 to s31 across a wait\n");
            for round in 0..ROUNDS {
                let differences = one_round(sys, &mut timer, round);
                let _ = console.write_all(line_of(differences));
            }
            let _ = console.write_all(b"float: done\n");
            // HA-ALLOW(HA-BOUNDED-LOOP): the task waits for ever after the last round.
            loop {
                let _ = sys.recv(0, false);
            }
        }
    }

    /// Gives the console line of a round with `differences` registers that changed.
    fn line_of(differences: u32) -> &'static [u8] {
        if differences == 0 {
            return b"float: round, each register kept\n";
        }
        b"float: round, a register differs\n"
    }

    /// Arms the timer, and runs one round with the receive of the timer bit as its system call.
    fn one_round<S: Sys>(sys: &S, timer: &mut Timer<S>, round: u32) -> u32 {
        timer.arm(sys.now_us().saturating_add(WAIT_US));
        let mut inbox = [0u8; hs_sophron_task::MAX_PAYLOAD];
        let words = encode_call(
            Syscall::Recv {
                mask: timer.bit(),
                accept_requests: false,
            },
            hs_sophron_task_rt::span_of(&[]),
            hs_sophron_task_rt::span_of_mut(&mut inbox),
        );
        let seed = round.wrapping_mul(0x0101_0101).wrapping_add(0x3F80_0000);
        // SAFETY: `sophron_float_round` follows the C calling convention: it takes a pointer to the
        // eight call words, which live for the call, and the seed, saves and restores each register
        // that the convention gives to the callee, and returns the count in r0.
        unsafe { sophron_float_round(&raw const words, seed) }
    }

    unsafe extern "C" {
        /// Writes `seed + n` to register sn for n from 0 to 31, executes the system call of the
        /// eight words at `words`, and gives the number of registers that no longer hold their
        /// value. The words go to r4 to r11, as the task interface needs (SPH-ARCH-V7M-002); the
        /// result words of the call are not read, because the call is a receive of the timer bit
        /// alone.
        fn sophron_float_round(words: *const CallWords, seed: u32) -> u32;
    }

    // The routine saves r4 to r11 and s16 to s31, which the calling convention gives to the callee,
    // and restores them before it returns; r0 to r3, r12 and s0 to s15 are the registers of the
    // caller. The supervisor call traps to the kernel, which resumes the task at the next
    // instruction with r0 to r3 and r12 as they were, and the result words in r4 to r11. The
    // assembler of the compiler does not take the floating-point unit from the target, so the
    // routine names it.
    core::arch::global_asm!(
        ".fpu fpv5-sp-d16",
        ".section .text.sophron_float_round,\"ax\",%progbits",
        ".global sophron_float_round",
        ".type sophron_float_round,%function",
        ".thumb_func",
        "sophron_float_round:",
        "push {{r4-r11, lr}}",
        "vpush {{s16-s31}}",
        ".irp n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31",
        "add r12, r1, #\\n",
        "vmov s\\n, r12",
        ".endr",
        "ldm r0, {{r4-r11}}",
        "svc #0",
        "movs r0, #0",
        ".irp n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31",
        "add r12, r1, #\\n",
        "vmov r4, s\\n",
        "cmp r4, r12",
        "it ne",
        "addne r0, #1",
        ".endr",
        "vpop {{s16-s31}}",
        "pop {{r4-r11, pc}}",
        ".size sophron_float_round, . - sophron_float_round",
    );
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
