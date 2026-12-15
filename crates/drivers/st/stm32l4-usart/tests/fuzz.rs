// @relation(SPH-DRV-STM32L4-031, SPH-DRV-STM32L4-034, SPH-DRV-STM32L4-035, SPH-DRV-STM32L4-037, SPH-DRV-STM32L4-039, SPH-DRV-STM32L4-040, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The driver against registers that read random values: no panic, no read outside the buffer,
//! and each result inside its bound.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division,
    missing_docs,
    reason = "test code; the model follows RM0394, chapters 11 and 39"
)]

mod model;

use std::cell::RefCell;
use std::rc::Rc;

use hs_sophron_stm32l4_usart::{Buffer, Config, MAX_WRITE, Registers, Usart};
use model::config;

/// A xorshift generator with a fixed seed, so that a failure repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn word(&mut self) -> u32 {
        self.next() as u32
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit
    }
}

type Shared = Rc<RefCell<Rng>>;

/// Registers whose each read gives a random value.
struct Noise(Shared);

impl Registers for Noise {
    fn read(&mut self, _offset: u32) -> u32 {
        self.0.borrow_mut().word()
    }

    fn write(&mut self, _offset: u32, _value: u32) {}
}

/// A buffer that fails the test on a read outside it.
struct Checked {
    capacity: usize,
}

impl Buffer for Checked {
    fn address(&self) -> u32 {
        0x2000_8000
    }

    fn capacity(&self) -> usize {
        self.capacity
    }

    fn read(&mut self, index: usize) -> u8 {
        assert!(
            index < self.capacity,
            "read of {index} in a buffer of {}",
            self.capacity
        );
        index as u8
    }
}

fn random_config(rng: &mut Rng) -> (Config, usize) {
    if rng.below(2) == 0 {
        let capacity = 2 + rng.below(300) as usize;
        return (config(), capacity);
    }
    let config = Config {
        kernel_clock_hz: rng.word(),
        cpu_clock_hz: rng.word(),
        baud: rng.word() >> rng.below(32),
        usart_base: rng.word(),
        channel: rng.below(10) as u8,
        request: rng.below(20) as u8,
    };
    (config, rng.below(70_000) as usize)
}

/// Random configurations, and random drains, writes and read-backs against random register
/// values, end with no panic. A drain gives at most N - 1 bytes and at most the length of its
/// slice, each count only grows, and a write ends.
///
/// @relation(SPH-DRV-STM32L4-031, SPH-DRV-STM32L4-034, SPH-DRV-STM32L4-035, SPH-DRV-STM32L4-037, SPH-DRV-STM32L4-039, SPH-DRV-STM32L4-040, scope=function, role=Verifies)
#[test]
fn survives_random_register_values() {
    let shared: Shared = Rc::new(RefCell::new(Rng(0x9E37_79B9_7F4A_7C15)));
    let mut out = [0u8; 400];
    let mut started = 0;
    for _ in 0..3_000 {
        let (config, capacity) = random_config(&mut shared.borrow_mut());
        let buffer = Checked { capacity };
        let result = Usart::start(
            Noise(shared.clone()),
            Noise(shared.clone()),
            buffer,
            config,
            0,
        );
        let Ok(mut usart) = result else {
            continue;
        };
        started += 1;
        let mut now = 0u64;
        let mut before = usart.counts();
        for _ in 0..20 {
            let mut rng = shared.borrow_mut();
            now = now.saturating_add(rng.below(10_000));
            let length = rng.below(out.len() as u64 + 1) as usize;
            let write = rng.below(MAX_WRITE as u64 + 4) as usize;
            drop(rng);
            let count = usart.drain(now, &mut out[..length]);
            assert!(
                count <= length && count < capacity,
                "{count} of {length}, N = {capacity}"
            );
            let counts = usart.counts();
            assert!(counts.framing >= before.framing && counts.noise >= before.noise);
            assert!(counts.overrun >= before.overrun && counts.late >= before.late);
            assert!(counts.position >= before.position);
            before = counts;
            let _ = usart.write(&out[..write]);
            let _ = usart.health();
        }
    }
    assert!(started > 1_000, "{started} configurations started");
}
