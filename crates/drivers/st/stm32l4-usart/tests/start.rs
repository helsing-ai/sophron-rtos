// @relation(SPH-DRV-STM32L4-030, SPH-DRV-STM32L4-031, SPH-DRV-STM32L4-032, SPH-DRV-STM32L4-033, SPH-DRV-STM32L4-034, SPH-DRV-STM32L4-039, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the start and the read-back of the USART driver against a model of the USART, the DMA
//! controller and the buffer.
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

use hs_sophron_stm32l4_usart::regs::{
    BRR, CCR_CIRC, CCR_DIR, CCR_EN, CCR_HTIE, CCR_MEM2MEM, CCR_MINC, CCR_MSIZE, CCR_PINC,
    CCR_PL_VERY_HIGH, CCR_PSIZE, CCR_TCIE, CCR_TEIE, CR1, CR1_M0, CR1_M1, CR1_OVER8, CR1_RE,
    CR1_TE, CR1_UE, CR2, CR2_STOP, CR3, CR3_DDRE, CR3_DMAR, CR3_ONEBIT, CR3_OVRDIS, Channel,
    DMA_CSELR, RDR,
};
use hs_sophron_stm32l4_usart::{Config, ConfigError, Health, Usart};
use model::{
    BUFFER_ADDRESS, Bench, DmaPort, Port, Ram, USART_BASE, UsartPort, bench, config, start,
};

/// One case of a changed register: its offset, and the field of the read-back that it clears.
type Case = (u32, fn(&mut Health));

const ALL_INTACT: Health = Health {
    cr1_intact: true,
    cr2_intact: true,
    cr3_intact: true,
    brr_intact: true,
    ccr_intact: true,
    cpar_intact: true,
    cmar_intact: true,
    selection_intact: true,
};

fn channel() -> Channel {
    Channel::new(5).expect("channel 5")
}

fn try_start(bench: &Bench, config: Config) -> Result<(), ConfigError> {
    let started = Usart::start(
        UsartPort(bench.clone()),
        DmaPort(bench.clone()),
        Ram(bench.clone()),
        config,
        0,
    );
    started.map(|_| ())
}

/// The start gives 8 data bits, one stop bit, no parity and oversampling by 16, with the
/// transmitter and the receiver on and no interrupt.
///
/// @relation(SPH-DRV-STM32L4-030, SPH-DRV-STM32L4-032, scope=function, role=Verifies)
#[test]
fn configures_8n1_with_16_times_oversampling() {
    let bench = bench(256);
    let usart = start(&bench);
    let hardware = bench.borrow();
    let cr1 = hardware.usart_register(CR1);
    assert_eq!(cr1 & (CR1_M0 | CR1_M1), 0, "8 data bits");
    assert_eq!(cr1 & CR1_OVER8, 0, "oversampling by 16");
    assert_eq!(cr1, CR1_UE | CR1_TE | CR1_RE, "no parity, no interrupt");
    assert_eq!(hardware.usart_register(CR2) & CR2_STOP, 0, "one stop bit");
    assert_eq!(hardware.usart_register(CR2), 0);
    assert_eq!(hardware.usart_register(BRR), 174);
    assert_eq!(usart.divider(), 174);
}

/// The start gives three samples, DMA reception, overrun detection, and the DMA going on after a
/// reception error.
///
/// @relation(SPH-DRV-STM32L4-032, scope=function, role=Verifies)
#[test]
fn configures_dma_reception_with_each_error_reported() {
    let bench = bench(256);
    let _usart = start(&bench);
    let cr3 = bench.borrow().usart_register(CR3);
    assert_eq!(cr3 & CR3_ONEBIT, 0, "three samples, so NF is reported");
    assert_eq!(cr3 & CR3_OVRDIS, 0, "ORE is reported");
    assert_eq!(cr3 & CR3_DDRE, 0, "the DMA goes on after an error");
    assert_eq!(cr3, CR3_DMAR);
}

/// The channel reads 8 bits from USART_RDR and writes 8 bits to the buffer, with memory
/// increment, circular mode and the priority very high, no interrupt, a count of N, and the
/// selection of USART1_RX.
///
/// @relation(SPH-DRV-STM32L4-033, scope=function, role=Verifies)
#[test]
fn configures_the_channel_in_circular_mode_from_rdr_to_the_buffer() {
    let bench = bench(256);
    let _usart = start(&bench);
    let hardware = bench.borrow();
    let channel = channel();
    let ccr = hardware.dma_register(channel.ccr);
    assert_eq!(
        ccr & (CCR_MINC | CCR_CIRC | CCR_EN),
        CCR_MINC | CCR_CIRC | CCR_EN
    );
    assert_eq!(ccr & CCR_PL_VERY_HIGH, CCR_PL_VERY_HIGH);
    assert_eq!(
        ccr & (CCR_DIR | CCR_PINC | CCR_MEM2MEM),
        0,
        "from the peripheral"
    );
    assert_eq!(ccr & (CCR_PSIZE | CCR_MSIZE), 0, "8 bits");
    assert_eq!(ccr & (CCR_TCIE | CCR_HTIE | CCR_TEIE), 0, "no interrupt");
    assert_eq!(hardware.dma_register(channel.cpar), USART_BASE + RDR);
    assert_eq!(hardware.dma_register(channel.cmar), BUFFER_ADDRESS);
    assert_eq!(hardware.dma_register(channel.cndtr), 256);
    assert_eq!(hardware.dma_register(DMA_CSELR), 0b0010 << 16, "C5S = 0010");
}

/// The selection of the channel changes only its own field of DMA_CSELR.
///
/// @relation(SPH-DRV-STM32L4-033, scope=function, role=Verifies)
#[test]
fn keeps_the_selection_of_the_other_channels() {
    let bench = bench(256);
    bench.borrow_mut().corrupt_dma(DMA_CSELR, 0x0FFF_FFFF);
    let _usart = start(&bench);
    assert_eq!(bench.borrow().dma_register(DMA_CSELR), 0x0FF2_FFFF);
}

/// The start stops the DMA requests, the channel and the USART, in that order. The channel then
/// runs before RE starts the reception, and the USART frame registers are written while UE = 0.
///
/// @relation(SPH-DRV-STM32L4-031, SPH-DRV-STM32L4-032, SPH-DRV-STM32L4-033, scope=function, role=Verifies)
#[test]
fn programs_the_channel_before_the_receiver_starts() {
    let bench = bench(256);
    let _usart = start(&bench);
    let writes = bench.borrow().writes.clone();
    let position = |port: Port, offset: u32, value: Option<u32>| {
        writes
            .iter()
            .position(|write| {
                write.0 == port && write.1 == offset && value.is_none_or(|value| write.2 == value)
            })
            .expect("the write is in the sequence")
    };
    let no_request = position(Port::Usart, CR3, Some(0));
    let stop = position(Port::Dma, channel().ccr, Some(0));
    let off = position(Port::Usart, CR1, Some(0));
    let enable = position(
        Port::Dma,
        channel().ccr,
        Some(hs_sophron_stm32l4_usart::regs::CCR_VALUE),
    );
    let brr = position(Port::Usart, BRR, None);
    let ue = position(Port::Usart, CR1, Some(CR1_UE));
    let re = position(Port::Usart, CR1, Some(CR1_UE | CR1_TE | CR1_RE));
    assert_eq!(no_request, 0, "the first write stops the DMA requests");
    assert!(no_request < stop && stop < off, "the order of the stop");
    assert!(off < enable && enable < brr && brr < ue && ue < re);
}

/// Gives [`config`] with one field changed by `change`.
fn changed(change: fn(&mut Config)) -> Config {
    let mut config = config();
    change(&mut config);
    config
}

/// A start over a running USART and channel stops them in the order of the manual: DMAR off
/// before the channel stops (RM0394, section 11.4.5), and the channel off before UE = 0 (section
/// 39.8.1). The reception then goes on from the start of the buffer.
///
/// @relation(SPH-DRV-STM32L4-031, SPH-DRV-STM32L4-033, scope=function, role=Verifies)
#[test]
fn restarts_a_running_receiver_in_the_order_of_the_manual() {
    let bench = bench(16);
    // The first driver leaves the USART and the channel as they are; a second driver starts over
    // them on new handles to the same model.
    let _running = start(&bench);
    bench.borrow_mut().receive_all(&[1, 2, 3]);
    let mut usart = Usart::start(
        UsartPort(bench.clone()),
        DmaPort(bench.clone()),
        Ram(bench.clone()),
        config(),
        0,
    )
    .expect("restart");
    assert!(!bench.borrow().ue_cleared_with_channel_on, "section 39.8.1");
    assert!(
        !bench.borrow().channel_stopped_with_requests_on,
        "section 11.4.5"
    );
    assert_eq!(usart.health(), ALL_INTACT);
    bench.borrow_mut().receive_all(&[4, 5]);
    let mut out = [0u8; 16];
    let count = usart.drain(10, &mut out);
    assert_eq!(&out[..count], &[4, 5]);
}

/// The release stops the reception before it gives the buffer back: DMAR, the channel and UE are
/// off, and a byte on the line does not reach the buffer.
///
/// @relation(SPH-DRV-STM32L4-031, scope=function, role=Verifies)
#[test]
fn release_stops_the_channel_before_it_gives_the_buffer_back() {
    let bench = bench(16);
    let usart = start(&bench);
    let (_usart_port, _dma_port, _ram) = usart.release();
    assert_eq!(
        bench.borrow().dma_register(channel().ccr) & CCR_EN,
        0,
        "channel off"
    );
    assert_eq!(bench.borrow().usart_register(CR3) & CR3_DMAR, 0, "DMAR off");
    assert_eq!(bench.borrow().usart_register(CR1) & CR1_UE, 0, "UE off");
    assert!(!bench.borrow().ue_cleared_with_channel_on, "section 39.8.1");
    assert!(
        !bench.borrow().channel_stopped_with_requests_on,
        "section 11.4.5"
    );
    bench.borrow_mut().receive_all(&[0x42]);
    assert_eq!(
        bench.borrow().ram[0],
        0xEE,
        "no write into the released buffer"
    );
}

/// Each refused configuration gives its error and writes no register.
///
/// @relation(SPH-DRV-STM32L4-034, scope=function, role=Verifies)
#[test]
fn refuses_each_bad_configuration_before_any_register_write() {
    let cases = [
        (
            changed(|c| c.kernel_clock_hz = 8_000_000),
            256,
            ConfigError::Baud,
        ),
        (changed(|c| c.baud = 0), 256, ConfigError::Baud),
        (
            changed(|c| c.kernel_clock_hz = 4_000_000),
            256,
            ConfigError::Divider,
        ),
        (changed(|c| c.channel = 0), 256, ConfigError::Channel),
        (changed(|c| c.channel = 8), 256, ConfigError::Channel),
        (changed(|c| c.request = 16), 256, ConfigError::Request),
        (config(), 1, ConfigError::Buffer),
        (config(), 0x1_0000, ConfigError::Buffer),
        (
            changed(|c| c.usart_base = u32::MAX - 4),
            256,
            ConfigError::Address,
        ),
    ];
    for (config, capacity, error) in cases {
        let bench = bench(capacity);
        let result = try_start(&bench, config);
        assert_eq!(result, Err(error), "{config:?}, N = {capacity}");
        assert!(bench.borrow().writes.is_empty(), "{error:?}: no write");
        assert_eq!(bench.borrow().isr_reads, 0, "{error:?}: no read");
    }
}

/// The limits that the configuration accepts: N = 2 and N = 65 535, channels 1 and 7, selection 15.
///
/// @relation(SPH-DRV-STM32L4-034, scope=function, role=Verifies)
#[test]
fn accepts_the_limits_of_the_configuration() {
    for capacity in [2, 0xFFFF] {
        assert_eq!(
            try_start(&bench(capacity), config()),
            Ok(()),
            "N = {capacity}"
        );
    }
    for channel in [1, 7] {
        let config = Config {
            channel,
            ..config()
        };
        assert_eq!(try_start(&bench(256), config), Ok(()), "channel {channel}");
    }
    let config = Config {
        request: 15,
        ..config()
    };
    assert_eq!(try_start(&bench(256), config), Ok(()));
}

/// After the start each configuration register reads back as written.
///
/// @relation(SPH-DRV-STM32L4-039, scope=function, role=Verifies)
#[test]
fn reads_back_an_intact_configuration() {
    let bench = bench(256);
    let mut usart = start(&bench);
    let writes = bench.borrow().writes.len();
    assert_eq!(usart.health(), ALL_INTACT);
    assert_eq!(
        bench.borrow().writes.len(),
        writes,
        "the read-back writes no register"
    );
    assert_eq!(bench.borrow().isr_reads, 0, "the read-back reads no status");
}

/// A change of each configuration register shows in its field of the read-back, and in no other.
///
/// @relation(SPH-DRV-STM32L4-039, scope=function, role=Verifies)
#[test]
fn reports_each_changed_register() {
    let channel = channel();
    let usart_cases: [Case; 4] = [
        (CR1, |health| health.cr1_intact = false),
        (CR2, |health| health.cr2_intact = false),
        (CR3, |health| health.cr3_intact = false),
        (BRR, |health| health.brr_intact = false),
    ];
    for (offset, expect) in usart_cases {
        let bench = bench(256);
        let mut usart = start(&bench);
        let value = bench.borrow().usart_register(offset) ^ 0x10;
        bench.borrow_mut().corrupt_usart(offset, value);
        let mut wanted = ALL_INTACT;
        expect(&mut wanted);
        assert_eq!(usart.health(), wanted, "USART offset {offset:#x}");
    }
    let dma_cases: [Case; 4] = [
        (channel.ccr, |health| health.ccr_intact = false),
        (channel.cpar, |health| health.cpar_intact = false),
        (channel.cmar, |health| health.cmar_intact = false),
        (DMA_CSELR, |health| health.selection_intact = false),
    ];
    for (offset, expect) in dma_cases {
        let bench = bench(256);
        let mut usart = start(&bench);
        let value = bench.borrow().dma_register(offset) ^ (1 << 17);
        bench.borrow_mut().corrupt_dma(offset, value);
        let mut wanted = ALL_INTACT;
        expect(&mut wanted);
        assert_eq!(usart.health(), wanted, "DMA offset {offset:#x}");
    }
}

/// A change of another channel's field of DMA_CSELR is not a change of this driver.
///
/// @relation(SPH-DRV-STM32L4-039, scope=function, role=Verifies)
#[test]
fn ignores_the_selection_of_other_channels_in_the_read_back() {
    let bench = bench(256);
    let mut usart = start(&bench);
    let value = bench.borrow().dma_register(DMA_CSELR) | 0x0F00_0000;
    bench.borrow_mut().corrupt_dma(DMA_CSELR, value);
    assert_eq!(usart.health(), ALL_INTACT);
}

/// A transfer error clears DMA_CCRx.EN, and the read-back shows it. A new start clears the flags
/// of the channel, so EN sets again and the reception goes on.
///
/// @relation(SPH-DRV-STM32L4-039, scope=function, role=Verifies)
#[test]
fn shows_a_transfer_error_and_restarts_after_it() {
    let bench = bench(16);
    // The first driver leaves the USART and the channel as they are; a second driver starts over
    // them on new handles to the same model.
    let _running = start(&bench);
    bench.borrow_mut().fail_transfer();
    let mut usart = Usart::start(
        UsartPort(bench.clone()),
        DmaPort(bench.clone()),
        Ram(bench.clone()),
        config(),
        0,
    )
    .expect("restart");
    assert!(
        usart.health().ccr_intact,
        "EN sets again after the flags clear"
    );
    bench.borrow_mut().receive_all(&[1, 2, 3]);
    let mut out = [0u8; 16];
    let count = usart.drain(10, &mut out);
    assert_eq!(&out[..count], &[1, 2, 3]);
}

/// Without the start, a channel that a transfer error stopped stays off: the read-back is the
/// only report of it.
///
/// @relation(SPH-DRV-STM32L4-039, scope=function, role=Verifies)
#[test]
fn reports_a_channel_that_a_transfer_error_stopped() {
    let bench = bench(16);
    let mut usart = start(&bench);
    bench.borrow_mut().fail_transfer();
    let health = usart.health();
    assert!(!health.ccr_intact);
    assert_eq!(
        Health {
            ccr_intact: true,
            ..health
        },
        ALL_INTACT
    );
}
