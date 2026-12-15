// @relation(SPH-LIB-DEV-070, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use embedded_hal::i2c::{ErrorKind, NoAcknowledgeSource};
use model::{Event, Op, Part, BUSY_WORD};
use reference::{
    assert_near, golden_coefficients, nominal_inches, reference_absolute_pa,
    reference_differential_pa, reference_pcomp, reference_temperature_c, GOLDEN_WORDS,
    INCH_OF_WATER_F64,
};

// A model of the part on the bus, and the reference formulas of the data sheet in `f64`.
mod model;
mod reference;

const RANGE: DifferentialRange = DifferentialRange::L30D;
const DIFFERENTIAL: Channel = Channel::Differential(RANGE);
const NO_COEFFICIENTS: [u16; COEFFICIENT_WORDS] = [0; COEFFICIENT_WORDS];

/// The named bits are the bits of table 7 (page 11).
/// @relation(SPH-LIB-DEV-071, scope=function, role=Verifies)
#[test]
fn status_bits_are_those_of_table_7() {
    assert_eq!(STATUS_POWER, 0x40);
    assert_eq!(STATUS_BUSY, 0x20);
    assert_eq!(STATUS_MODE_MASK, 0x18);
    assert_eq!(STATUS_MODE_DIFFERENTIAL_NORMAL, 0x10);
    assert_eq!(STATUS_MODE_ABSOLUTE_NORMAL, 0x00);
    assert_eq!(STATUS_MEMORY_ERROR, 0x04);
    assert_eq!(STATUS_ALU_ERROR, 0x01);
    assert_eq!(GOOD_STATUS_DIFFERENTIAL, 0x50);
    assert_eq!(GOOD_STATUS_ABSOLUTE, 0x40);
}

/// Only 0x50 is ready on the differential channel and only 0x40 on the absolute channel. Only the
/// good status with bit 5 set (0x70, 0x60) is busy. Each other status of the 256 is a fault, 0xFF
/// included.
/// @relation(SPH-LIB-DEV-071, scope=function, role=Verifies)
#[test]
fn only_the_good_status_is_ready_and_bit_5_is_busy() {
    for (channel, good) in [(DIFFERENTIAL, 0x50u8), (Channel::Absolute, 0x40u8)] {
        assert_eq!(classify(channel, 0xFF), Err(Fault { status: 0xFF }));
        for status in 0..=u8::MAX {
            let expected = if status == good {
                Ok(Status::Ready)
            } else if status == good | 0x20 {
                Ok(Status::Busy)
            } else {
                Err(Fault { status })
            };
            assert_eq!(
                classify(channel, status),
                expected,
                "{channel:?} 0x{status:02X}"
            );
        }
    }
}

/// The good status of one channel is a command fault on the other: the mode bits differ.
/// @relation(SPH-LIB-DEV-071, scope=function, role=Verifies)
#[test]
fn the_good_status_of_one_channel_is_a_fault_on_the_other() {
    let on_absolute = classify(Channel::Absolute, 0x50).expect_err("0x50 on the absolute channel");
    assert!(on_absolute.command_fault(Channel::Absolute));
    let on_differential =
        classify(DIFFERENTIAL, 0x40).expect_err("0x40 on the differential channel");
    assert!(on_differential.command_fault(DIFFERENTIAL));
}

/// Each fault bit of table 7 is named for the log.
/// @relation(SPH-LIB-DEV-071, scope=function, role=Verifies)
#[test]
fn fault_names_each_bit_of_table_7() {
    let memory = classify(DIFFERENTIAL, 0x54).expect_err("EEPROM checksum fail");
    assert!(memory.memory_error());
    assert!(!memory.alu_error() && !memory.no_power() && !memory.command_fault(DIFFERENTIAL));
    let alu = classify(Channel::Absolute, 0x41).expect_err("ALU error");
    assert!(alu.alu_error());
    assert!(!alu.memory_error() && !alu.no_power() && !alu.command_fault(Channel::Absolute));
    let no_power = classify(Channel::Absolute, 0x00).expect_err("no power bit");
    assert!(no_power.no_power());
    assert!(!no_power.command_fault(Channel::Absolute));
}

/// The addresses are 38 and 39 (page 4).
/// @relation(SPH-LIB-DEV-070, scope=function, role=Verifies)
#[test]
fn each_channel_has_its_own_address() {
    assert_eq!(Channel::Differential(DifferentialRange::L30D).address(), 38);
    assert_eq!(Channel::Absolute.address(), 39);
}

/// Each command byte is the byte of table 1 (page 9). The `match` has no wildcard,
/// so a new command does not compile until the test names its byte.
/// @relation(SPH-LIB-DEV-073, scope=function, role=Verifies)
#[test]
fn command_bytes_are_those_of_table_1() {
    for command in Command::ALL {
        let expected = match command {
            Command::Single => 0xAA,
            Command::Average2 => 0xAC,
            Command::Average4 => 0xAD,
            Command::Average8 => 0xAE,
            Command::Average16 => 0xAF,
        };
        assert_eq!(command.byte(), expected, "{command:?}");
    }
}

/// Each data update time is the maximum of the table of page 3.
/// @relation(SPH-LIB-DEV-073, scope=function, role=Verifies)
#[test]
fn update_times_are_the_maxima_of_page_3() {
    let differential = Channel::Differential(DifferentialRange::L05D);
    for command in Command::ALL {
        let (diff_us, abs_us) = match command {
            Command::Single => (2_200, 5_400),
            Command::Average2 => (4_200, 10_600),
            Command::Average4 => (8_200, 21_100),
            Command::Average8 => (16_200, 41_900),
            Command::Average16 => (32_100, 83_300),
        };
        assert_eq!(
            differential.update_time_max_us(command),
            diff_us,
            "{command:?}"
        );
        assert_eq!(
            Channel::Absolute.update_time_max_us(command),
            abs_us,
            "{command:?}"
        );
    }
}

/// The coefficient words are at 43 to 52 on the differential channel and 47 to 56 on the absolute
/// channel (page 10, tables 2 and 3).
/// @relation(SPH-LIB-DEV-072, scope=function, role=Verifies)
#[test]
fn coefficient_addresses_are_those_of_table_2() {
    let differential = Channel::Differential(DifferentialRange::L30D).coefficient_addresses();
    assert_eq!(
        differential,
        [0x2B, 0x2C, 0x2D, 0x2E, 0x2F, 0x30, 0x31, 0x32, 0x33, 0x34]
    );
    let absolute = Channel::Absolute.coefficient_addresses();
    assert_eq!(
        absolute,
        [0x2F, 0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38]
    );
}

/// The full scale of each standard part of page 2 in pascals is its range in inches of water times
/// the conventional inch of water, 25.4 mm of water under standard gravity, to 1 mPa.
/// @relation(SPH-LIB-DEV-074, scope=function, role=Verifies)
#[test]
fn each_range_is_the_range_of_page_2_in_pascals() {
    for range in DifferentialRange::ALL {
        let expected = nominal_inches(range) * INCH_OF_WATER_F64;
        assert_near(
            f64::from(range.full_scale_pa()),
            expected,
            1.0e-3 + expected * f64::from(f32::EPSILON),
            "full scale",
        );
    }
}

/// The tolerance of the `f32` compensation against the `f64` reference, in 24-bit counts.
///
/// The raw counts and their difference from the middle are exact in `f32`. The normalised pressure,
/// its powers, the four terms of the linearity correction and their sum each round once, to half
/// an ulp of a value of magnitude 2 or less, so the corrected pressure holds at most about 6 ulp of
/// 1.0 of error when each coefficient is 0.1 or less, as in these vectors. The temperature
/// correction is less than 1 % of the full scale, so its own rounding is negligible. The final
/// scale to 2²⁴ counts turns 6 ulp of 1.0 into 6 counts and adds half a count. 8 counts holds that
/// bound. One count is 0.4 mPa on a ±10 inH2O part and 0.07 Pa on the absolute channel.
const COMPENSATION_TOLERANCE_COUNTS: f64 = 8.0;

/// The relative tolerance of the `f32` transfer functions against the `f64` reference: about 16
/// times the unit rounding error of `f32` (2⁻²⁴), for the five rounded operations of a transfer
/// function.
const TRANSFER_RELATIVE_TOLERANCE: f64 = 1.0e-6;

/// Each word lands in its coefficient: A to D as [high : low] two's complement, TC50H and TC50L
/// from the high and the low byte of word 8, and Es from the low byte of word 9 (DS-0432 Rev E,
/// pages 10 and 14).
/// @relation(SPH-LIB-DEV-072, scope=function, role=Verifies)
#[test]
fn words_assemble_into_the_coefficients_of_table_2() {
    let c = Coefficients::from_words(&[
        0x1234, 0x5678, 0xFFFF, 0xFFFE, 0x8000, 0x0000, 0x7FFF, 0xFFFF, 0x80FF, 0xAAC8,
    ]);
    assert_eq!(c.a, 0x1234_5678);
    assert_eq!(c.b, -2);
    assert_eq!(c.c, i32::MIN);
    assert_eq!(c.d, i32::MAX);
    assert_eq!(c.tc50h, -128);
    assert_eq!(c.tc50l, -1);
    // The high byte of word 9 is 0 in table 2; only the low byte is Es.
    assert_eq!(c.es, -56);
    let golden = golden_coefficients();
    assert_eq!(
        (golden.tc50h, golden.tc50l, golden.es),
        (25, -40, 60),
        "the golden words"
    );
}

/// With each coefficient zero at the reference temperature, the compensation gives the raw count
/// back within 1.5 counts. The formulas of the data sheet normalise by 0x7FFFFF and scale back by
/// 0xFFFFFF, which puts the result up to one count below the raw count; the rounding of `f32` at
/// 2²⁰ to 2²⁴ adds up to half a count.
/// @relation(SPH-LIB-DEV-074, scope=function, role=Verifies)
#[test]
fn zero_coefficients_give_the_raw_count() {
    let zero = Coefficients::default();
    for raw in [
        1, 0x10_0000, 0x7F_FFFF, 0x80_0000, 0x80_0001, 0xC0_0000, 0xFF_FFFE,
    ] {
        let pcomp = compensate(&zero, raw, TREF_COUNTS);
        assert_near(f64::from(pcomp), f64::from(raw), 1.5, "identity");
    }
}

/// The `f32` compensation agrees with the `f64` reference of the data sheet formulas, above,
/// at and below 25 °C, over the pressure range, within [`COMPENSATION_TOLERANCE_COUNTS`].
/// @relation(SPH-LIB-DEV-074, scope=function, role=Verifies)
#[test]
fn compensation_agrees_with_the_data_sheet_formulas() {
    let c = golden_coefficients();
    let pressures = [
        0x00_0001, 0x19_9999, 0x40_0000, 0x7F_0000, 0x80_0000, 0x8A_BCDE, 0xC0_0000, 0xE6_6666,
        0xFF_FFFE,
    ];
    // 25 °C, then about -44 °C, 0 °C, 55.5 °C and 79.7 °C.
    let temperatures = [TREF_COUNTS, 0x01_A6F4, 0x4A_5294, 0xA6_0000, 0xCE_0000];
    for raw_pressure in pressures {
        for raw_temperature in temperatures {
            let actual = compensate(&c, raw_pressure, raw_temperature);
            let expected = reference_pcomp(&c, raw_pressure, raw_temperature);
            assert_near(
                f64::from(actual),
                expected,
                COMPENSATION_TOLERANCE_COUNTS,
                &format!("P 0x{raw_pressure:06X}, T 0x{raw_temperature:06X}"),
            );
        }
    }
}

/// The temperature correction acts: away from 25 °C the result differs from the linearity
/// correction alone, with TC50H above and TC50L below the reference.
/// @relation(SPH-LIB-DEV-074, scope=function, role=Verifies)
#[test]
fn temperature_correction_uses_tc50h_above_and_tc50l_below_25_c() {
    let c = golden_coefficients();
    let raw_pressure = 0xC0_0000;
    let at_reference = compensate(&c, raw_pressure, TREF_COUNTS);
    let hot = compensate(&c, raw_pressure, TREF_COUNTS + 4_000_000);
    let cold = compensate(&c, raw_pressure, TREF_COUNTS - 4_000_000);
    // TC50H is positive: a hot reading moves down. TC50L is negative and Tdiff is negative: a cold
    // reading moves down as well.
    assert!(
        hot < at_reference - 100.0,
        "hot {hot} against {at_reference}"
    );
    assert!(
        cold < at_reference - 100.0,
        "cold {cold} against {at_reference}"
    );
    let mut only_high = c;
    only_high.tc50l = 0;
    assert_eq!(
        compensate(&only_high, raw_pressure, TREF_COUNTS - 4_000_000),
        at_reference,
        "below 25 °C only TC50L acts"
    );
    let mut only_low = c;
    only_low.tc50h = 0;
    assert_eq!(
        compensate(&only_low, raw_pressure, TREF_COUNTS + 4_000_000),
        at_reference,
        "above 25 °C only TC50H acts"
    );
}

/// The worked examples of page 16, for a ±10 inH2O part: Pcomp 9145890 gives
/// 1.1284 inH2O and 3000000 gives -8.0297 inH2O. The tolerance is half of the last digit that the
/// data sheet prints.
/// @relation(SPH-LIB-DEV-074, scope=function, role=Verifies)
#[test]
// 1.1284 is the figure that the data sheet prints, not an approximation of 2/√π.
#[allow(clippy::approx_constant)]
fn differential_transfer_function_gives_the_examples_of_page_16() {
    let range = DifferentialRange::L10D;
    let inch = range.full_scale_pa() / 10.0;
    let high = differential_pascals(range, 9_145_890.0) / inch;
    assert_near(f64::from(high), 1.1284, 0.000_05, "9145890");
    let low = differential_pascals(range, 3_000_000.0) / inch;
    assert_near(f64::from(low), -8.0297, 0.000_05, "3000000");
}

/// The worked example of page 16, for the absolute channel: Pcomp 9145890 gives
/// 806.42 mbar. The tolerance is half of the last digit that the data sheet prints.
/// @relation(SPH-LIB-DEV-074, scope=function, role=Verifies)
#[test]
fn absolute_transfer_function_gives_the_example_of_page_16() {
    let mbar = absolute_pascals(9_145_890.0) / MILLIBAR_PA;
    assert_near(f64::from(mbar), 806.42, 0.005, "9145890");
}

/// The transfer functions agree with the `f64` reference over the count range, for each range of
/// the differential channel and for the absolute channel.
/// @relation(SPH-LIB-DEV-074, scope=function, role=Verifies)
#[test]
fn transfer_functions_agree_with_page_4() {
    let counts = [
        0.0,
        1_677_722.0,
        5_033_165.0,
        8_388_608.0,
        11_744_051.0,
        15_099_494.0,
    ];
    for pdig in counts {
        for range in DifferentialRange::ALL {
            let expected = reference_differential_pa(range, pdig);
            let actual = f64::from(differential_pascals(range, pdig as f32));
            let tolerance = TRANSFER_RELATIVE_TOLERANCE * expected.abs() + 1.0e-6;
            assert_near(actual, expected, tolerance, &format!("{range:?} {pdig}"));
        }
        let expected = reference_absolute_pa(pdig);
        let actual = f64::from(absolute_pascals(pdig as f32));
        let tolerance = TRANSFER_RELATIVE_TOLERANCE * expected.abs();
        assert_near(actual, expected, tolerance, &format!("absolute {pdig}"));
    }
}

/// The span points of page 3 give the ends of the range: the offset plus or minus 0.4 · 2²⁴ gives
/// ±30 inH2O on an L30D, and 0.1 · 2²⁴ and 0.9 · 2²⁴ give 250 mbar and 1250 mbar.
/// @relation(SPH-LIB-DEV-074, scope=function, role=Verifies)
#[test]
fn span_points_of_page_3_give_the_ends_of_the_range() {
    let span = 0.4 * 16_777_216.0;
    let range = DifferentialRange::L30D;
    let top = differential_pascals(range, 8_388_608.0 + span);
    let bottom = differential_pascals(range, 8_388_608.0 - span);
    assert_near(f64::from(top), 30.0 * INCH_OF_WATER_F64, 0.01, "+30 inH2O");
    assert_near(
        f64::from(bottom),
        -30.0 * INCH_OF_WATER_F64,
        0.01,
        "-30 inH2O",
    );
    let low = absolute_pascals(0.1 * 16_777_216.0);
    let high = absolute_pascals(0.9 * 16_777_216.0);
    assert_near(f64::from(low), 25_000.0, 0.01, "250 mbar");
    assert_near(f64::from(high), 125_000.0, 0.01, "1250 mbar");
}

/// The full scale of the AUAV-L30D is 7472.667 Pa: 30 inH2O of the conventional inch of water, not
/// the 7464 Pa of an inch of 248.8 Pa.
/// @relation(SPH-LIB-DEV-074, scope=function, role=Verifies)
#[test]
fn the_l30d_full_scale_uses_the_conventional_inch() {
    let full_scale = f64::from(DifferentialRange::L30D.full_scale_pa());
    assert_near(full_scale, 7_472.667_3, 1.0e-3, "NIST SP 811");
    assert!((full_scale - 30.0 * 248.8).abs() > 8.0);
    assert_near(nominal_inches(DifferentialRange::L30D), 30.0, 0.0, "page 2");
}

/// The temperature transfer function of page 4 gives 25 °C at the reference count of page 15,
/// -45 °C at the count 0 and 110 °C at 2²⁴.
/// @relation(SPH-LIB-DEV-070, scope=function, role=Verifies)
#[test]
fn temperature_transfer_function_of_page_4() {
    assert_near(
        f64::from(temperature_celsius(TREF_COUNTS)),
        25.0,
        0.001,
        "Tref",
    );
    assert_near(f64::from(temperature_celsius(0)), -45.0, 1.0e-6, "0");
    assert_near(
        f64::from(temperature_celsius(0xFF_FFFF)),
        110.0,
        0.001,
        "max",
    );
}

/// The limits are the range of the part widened by 1 %: ±30.3 inH2O on an L30D, and 240 mbar to
/// 1260 mbar on the absolute channel.
/// @relation(SPH-LIB-DEV-076, scope=function, role=Verifies)
#[test]
fn pressure_limits_are_the_range_with_one_percent() {
    let (low, high) = pressure_limits_pascals(Channel::Differential(DifferentialRange::L30D));
    assert_near(f64::from(high), 30.3 * INCH_OF_WATER_F64, 0.01, "high");
    assert_near(f64::from(low), -30.3 * INCH_OF_WATER_F64, 0.01, "low");
    let (low, high) = pressure_limits_pascals(Channel::Absolute);
    assert_near(f64::from(low), 24_000.0, 0.01, "low");
    assert_near(f64::from(high), 126_000.0, 0.01, "high");
}

fn part(words: [u16; COEFFICIENT_WORDS]) -> Part {
    Part::new(RANGE, words)
}

fn configured(part: &Part, channel: Channel) -> Auav<Part> {
    let mut auav = Auav::new(part.clone(), channel);
    auav.configure(&mut part.delay())
        .expect("configure reads each coefficient");
    part.clear_events();
    auav
}

fn ops(events: &[Event]) -> Vec<Op> {
    events.iter().map(|e| e.op).collect()
}

fn set_result(part: &Part, address: u8, pressure: u32, temperature: u32) {
    part.set(address, |c| {
        c.pressure = pressure;
        c.temperature = temperature;
    });
}

/// Configure follows page 12 on each channel: the power-on delay, Start-Single, more than 10 ms,
/// a discarded data read, then a memory read request and a memory data read for each coefficient
/// word in the order of table 2, each read 2 ms or more after its request. The model fails the
/// test on a shorter wait.
/// @relation(SPH-LIB-DEV-072, SPH-LIB-DEV-073, scope=function, role=Verifies)
#[test]
fn configure_follows_page_12_and_reads_each_coefficient_word() {
    for channel in [DIFFERENTIAL, Channel::Absolute] {
        let part = part(GOLDEN_WORDS);
        let mut auav = Auav::new(part.clone(), channel);
        auav.configure(&mut part.delay()).expect("configure");
        let events = part.events();
        let mut expected = vec![Op::Write(0xAA), Op::Read(DATA_READ_BYTES)];
        for address in channel.coefficient_addresses() {
            expected.push(Op::Write(address));
            expected.push(Op::Read(MEMORY_READ_BYTES));
        }
        assert_eq!(ops(&events), expected, "{channel:?}");
        assert!(events.iter().all(|e| e.address == channel.address()));
        assert_eq!(events[0].at_ns, u64::from(POWER_ON_DELAY_US) * 1000);
        assert!(events[1].at_ns - events[0].at_ns > 10_000_000);
        for pair in events[2..].chunks(2) {
            assert!(pair[1].at_ns - pair[0].at_ns >= 2_000_000, "{pair:?}");
        }
        assert_eq!(auav.coefficients(), Some(golden_coefficients()));
    }
}

/// A busy memory reply gets a new request with two times the wait: 2 ms, 4 ms, then 8 ms. The
/// driver takes the word only from the reply with the good status, not from a busy reply.
/// @relation(SPH-LIB-DEV-072, scope=function, role=Verifies)
#[test]
fn configure_retries_a_busy_word_with_a_longer_wait() {
    let part = part(GOLDEN_WORDS);
    let mut auav = Auav::new(part.clone(), DIFFERENTIAL);
    part.set(DIFFERENTIAL_ADDRESS, |c| c.busy_memory_replies = 2);
    auav.configure(&mut part.delay())
        .expect("the third reply is good");
    let events = part.events();
    let first_word: Vec<(Op, u64)> = events[2..8].iter().map(|e| (e.op, e.at_ns)).collect();
    let waits: Vec<u64> = first_word.chunks(2).map(|p| p[1].1 - p[0].1).collect();
    assert_eq!(waits, [2_000_000, 4_000_000, 8_000_000]);
    for (op, _) in first_word.chunks(2).map(|p| p[0]) {
        assert_eq!(op, Op::Write(0x2B));
    }
    assert_eq!(auav.coefficients(), Some(golden_coefficients()));
    assert_ne!(GOLDEN_WORDS[0].to_be_bytes(), BUSY_WORD);
}

/// A word that stays busy after three requests refuses the channel, and the driver then gives no
/// sample.
/// @relation(SPH-LIB-DEV-072, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_word_that_stays_busy() {
    let part = part(GOLDEN_WORDS);
    let mut auav = Auav::new(part.clone(), Channel::Absolute);
    part.set(ABSOLUTE_ADDRESS, |c| {
        c.busy_memory_replies = MEMORY_READ_ATTEMPTS
    });
    let error = auav
        .configure(&mut part.delay())
        .expect_err("busy three times");
    assert_eq!(error, Error::CoefficientBusy { address: 0x2F });
    assert_eq!(auav.coefficients(), None);
    assert_eq!(auav.start(Command::Single), Err(Error::NotConfigured));
    assert_eq!(auav.read_sample(), Err(Error::NotConfigured));
}

/// A memory reply with a fault status refuses the channel: an EEPROM checksum fail, a command
/// fault, an ALU error, and the good status of the other channel.
/// @relation(SPH-LIB-DEV-071, SPH-LIB-DEV-072, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_fault_status() {
    for status in [0x54, 0x58, 0x51, 0x40, 0x00] {
        let part = part(GOLDEN_WORDS);
        let mut auav = Auav::new(part.clone(), DIFFERENTIAL);
        part.set(DIFFERENTIAL_ADDRESS, |c| c.status_override = Some(status));
        let error = auav.configure(&mut part.delay()).expect_err("a fault");
        assert_eq!(error, Error::Fault(Fault { status }), "0x{status:02X}");
        assert_eq!(auav.coefficients(), None);
    }
}

/// Before `configure`, the driver refuses each operation that needs the coefficients, with no bus
/// access.
/// @relation(SPH-LIB-DEV-072, scope=function, role=Verifies)
#[test]
fn no_sample_and_no_command_before_configure() {
    let part = part(GOLDEN_WORDS);
    let mut auav = Auav::new(part.clone(), DIFFERENTIAL);
    assert_eq!(auav.start(Command::Average8), Err(Error::NotConfigured));
    assert_eq!(auav.read_sample(), Err(Error::NotConfigured));
    assert_eq!(auav.read_status(), Err(Error::NotConfigured));
    assert_eq!(auav.health(), Err(Error::NotConfigured));
    assert_eq!(
        auav.measure(&mut part.delay(), Command::Single),
        Err(Error::NotConfigured)
    );
    assert!(part.events().is_empty());
}

/// The probe gives the status byte of one status read, before `configure` too, and does not judge
/// it.
/// @relation(SPH-LIB-DEV-071, scope=function, role=Verifies)
#[test]
fn probe_gives_the_status_byte_of_one_read() {
    let part = part(GOLDEN_WORDS);
    let mut differential = Auav::new(part.clone(), DIFFERENTIAL);
    assert_eq!(differential.probe(), Ok(0x50));
    part.set(ABSOLUTE_ADDRESS, |c| c.status_override = Some(0x44));
    let mut absolute = Auav::new(part.clone(), Channel::Absolute);
    assert_eq!(absolute.probe(), Ok(0x44));
    assert_eq!(ops(&part.events()), [Op::Read(1), Op::Read(1)]);
}

/// Health is one status read and sends no command. A busy part is healthy; a fault status is an
/// error.
/// @relation(SPH-LIB-DEV-071, scope=function, role=Verifies)
#[test]
fn health_is_one_status_read_and_no_command() {
    let part = part(GOLDEN_WORDS);
    let mut auav = configured(&part, DIFFERENTIAL);
    assert_eq!(auav.health(), Ok(()));
    part.set(DIFFERENTIAL_ADDRESS, |c| c.status_override = Some(0x70));
    assert_eq!(auav.health(), Ok(()), "busy");
    for status in [0x54, 0x51, 0x40, 0x10] {
        part.set(DIFFERENTIAL_ADDRESS, |c| c.status_override = Some(status));
        assert_eq!(auav.health(), Err(Error::Fault(Fault { status })));
    }
    assert!(ops(&part.events()).iter().all(|op| *op == Op::Read(1)));
}

/// The measurement cycle of a task: start writes one command byte, the status reads report busy
/// and then ready, and the data read gives the compensated sample. The pressure agrees with the
/// `f64` reference of the data sheet formulas.
/// @relation(SPH-LIB-DEV-070, SPH-LIB-DEV-074, scope=function, role=Verifies)
#[test]
fn start_poll_and_read_give_the_compensated_differential_sample() {
    let part = part(GOLDEN_WORDS);
    let mut auav = configured(&part, DIFFERENTIAL);
    let (raw_pressure, raw_temperature) = (0x9A_BCDE, 0xA6_0000);
    set_result(&part, DIFFERENTIAL_ADDRESS, raw_pressure, raw_temperature);
    part.set(DIFFERENTIAL_ADDRESS, |c| c.busy_replies_per_command = 2);
    auav.start(Command::Average8).expect("start");
    assert_eq!(auav.read_status(), Ok(Status::Busy));
    assert_eq!(auav.read_status(), Ok(Status::Busy));
    assert_eq!(auav.read_status(), Ok(Status::Ready));
    let sample = auav.read_sample().expect("read").expect("a new sample");
    assert_eq!(
        ops(&part.events()),
        [
            Op::Write(0xAE),
            Op::Read(1),
            Op::Read(1),
            Op::Read(1),
            Op::Read(7)
        ]
    );
    let pcomp = reference_pcomp(&golden_coefficients(), raw_pressure, raw_temperature);
    let expected = reference_differential_pa(RANGE, pcomp);
    let pascals_per_count = 1.25 * 60.0 * INCH_OF_WATER_F64 / 16_777_216.0;
    let tolerance = COMPENSATION_TOLERANCE_COUNTS * pascals_per_count
        + TRANSFER_RELATIVE_TOLERANCE * expected.abs();
    assert_near(
        f64::from(sample.pressure_pascals()),
        expected,
        tolerance,
        "pressure",
    );
    assert_near(
        f64::from(sample.sensor_temperature_celsius()),
        reference_temperature_c(raw_temperature),
        1.0e-4,
        "temperature",
    );
}

/// The absolute channel gives the absolute pressure with its own coefficients and transfer
/// function.
/// @relation(SPH-LIB-DEV-070, SPH-LIB-DEV-074, scope=function, role=Verifies)
#[test]
fn absolute_channel_gives_the_compensated_absolute_sample() {
    let part = part(GOLDEN_WORDS);
    let mut auav = configured(&part, Channel::Absolute);
    let (raw_pressure, raw_temperature) = (0x8F_1234, 0x30_0000);
    set_result(&part, ABSOLUTE_ADDRESS, raw_pressure, raw_temperature);
    let sample = auav
        .measure(&mut part.delay(), Command::Average16)
        .expect("a sample");
    let pcomp = reference_pcomp(&golden_coefficients(), raw_pressure, raw_temperature);
    let expected = reference_absolute_pa(pcomp);
    let pascals_per_count = 1.25 * 100_000.0 / 16_777_216.0;
    let tolerance = COMPENSATION_TOLERANCE_COUNTS * pascals_per_count
        + TRANSFER_RELATIVE_TOLERANCE * expected.abs();
    assert_near(
        f64::from(sample.pressure_pascals()),
        expected,
        tolerance,
        "pressure",
    );
    assert_near(
        f64::from(sample.sensor_temperature_celsius()),
        reference_temperature_c(raw_temperature),
        1.0e-4,
        "temperature",
    );
}

/// Two drivers serve the two channels of one part, each at its own address, with no access to the
/// other channel.
/// @relation(SPH-LIB-DEV-070, scope=function, role=Verifies)
#[test]
fn both_channels_of_one_part_are_served_by_their_own_address() {
    let part = part(NO_COEFFICIENTS);
    let mut differential = configured(&part, DIFFERENTIAL);
    let mut absolute = configured(&part, Channel::Absolute);
    // With no coefficient, 0x800000 is 0 Pa on the differential channel and 750 mbar on the
    // absolute channel (page 4).
    set_result(&part, DIFFERENTIAL_ADDRESS, 0x80_0000, 7_576_807);
    set_result(&part, ABSOLUTE_ADDRESS, 0x80_0000, 7_576_807);
    let mut delay = part.delay();
    let d = differential
        .measure(&mut delay, Command::Average8)
        .expect("differential");
    let a = absolute
        .measure(&mut delay, Command::Average8)
        .expect("absolute");
    assert_near(f64::from(d.pressure_pascals()), 0.0, 0.01, "differential");
    assert_near(f64::from(a.pressure_pascals()), 75_000.0, 0.1, "absolute");
    assert_eq!(part.writes(DIFFERENTIAL_ADDRESS), [0xAE]);
    assert_eq!(part.writes(ABSOLUTE_ADDRESS), [0xAE]);
}

/// While the part is busy, a read gives `Ok(None)`, and the next read after the end of busy gives
/// the sample. A read after that, with no new start, is refused: the part still gives the good
/// status, so the driver keeps the state.
/// @relation(SPH-LIB-DEV-071, scope=function, role=Verifies)
#[test]
fn read_sample_gives_none_while_busy_and_refuses_a_second_read() {
    let part = part(GOLDEN_WORDS);
    let mut auav = configured(&part, DIFFERENTIAL);
    part.set(DIFFERENTIAL_ADDRESS, |c| c.busy_replies_per_command = 1);
    auav.start(Command::Single).expect("start");
    assert_eq!(auav.read_sample(), Ok(None));
    assert!(auav.read_sample().expect("read").is_some());
    assert_eq!(auav.read_sample(), Err(Error::NotStarted));
}

/// A read of a sample takes only the good status of the channel. The good status with bit 5 set
/// gives `Ok(None)`, and each other status of the 256 is a fault that ends the measurement.
/// @relation(SPH-LIB-DEV-071, scope=function, role=Verifies)
#[test]
fn read_sample_accepts_only_the_good_status() {
    for (channel, good) in [(DIFFERENTIAL, 0x50u8), (Channel::Absolute, 0x40u8)] {
        let part = part(GOLDEN_WORDS);
        let mut auav = configured(&part, channel);
        for status in 0..=u8::MAX {
            part.set(channel.address(), |c| c.status_override = Some(status));
            auav.start(Command::Single).expect("start");
            let result = auav.read_sample();
            if status == good {
                assert!(matches!(result, Ok(Some(_))), "0x{status:02X}: {result:?}");
            } else if status == good | 0x20 {
                assert_eq!(result, Ok(None), "0x{status:02X}");
            } else {
                assert_eq!(
                    result,
                    Err(Error::Fault(Fault { status })),
                    "0x{status:02X}"
                );
                assert_eq!(auav.read_sample(), Err(Error::NotStarted));
            }
        }
    }
}

/// A raw count of 0 or 0xFFFFFF is refused as saturated, with a mask that names each output.
/// @relation(SPH-LIB-DEV-076, scope=function, role=Verifies)
#[test]
fn read_sample_refuses_a_saturated_count() {
    let cases = [
        (0, 7_576_807, SATURATED_PRESSURE),
        (0xFF_FFFF, 7_576_807, SATURATED_PRESSURE),
        (0x80_0000, 0, SATURATED_TEMPERATURE),
        (0x80_0000, 0xFF_FFFF, SATURATED_TEMPERATURE),
        (0, 0xFF_FFFF, SATURATED_PRESSURE | SATURATED_TEMPERATURE),
    ];
    let part = part(GOLDEN_WORDS);
    let mut auav = configured(&part, Channel::Absolute);
    for (pressure, temperature, counts) in cases {
        set_result(&part, ABSOLUTE_ADDRESS, pressure, temperature);
        let result = auav.measure(&mut part.delay(), Command::Single);
        assert_eq!(
            result,
            Err(Error::Saturated { channels: counts }),
            "P 0x{pressure:06X}, T 0x{temperature:06X}"
        );
    }
}

/// A pressure outside the range of the part widened by 1 % is refused: ±30.3 inH2O on an L30D,
/// and 240 mbar to 1260 mbar on the absolute channel. With no coefficient, the count gives the
/// pressure through the transfer function alone.
/// @relation(SPH-LIB-DEV-076, scope=function, role=Verifies)
#[test]
fn read_sample_refuses_a_pressure_outside_the_range() {
    let span = 16_777_216.0_f64;
    // The fraction of 2²⁴ of each count, and whether the driver accepts it.
    let differential = [
        (0.5 + 0.400, true),  // +30.0 inH2O
        (0.5 + 0.403, true),  // +30.2 inH2O
        (0.5 + 0.405, false), // +30.4 inH2O
        (0.5 - 0.403, true),
        (0.5 - 0.405, false),
    ];
    let absolute = [
        (0.900, true),  // 1250 mbar
        (0.907, true),  // 1258.75 mbar
        (0.909, false), // 1261.25 mbar
        (0.093, true),  // 241.25 mbar
        (0.091, false), // 238.75 mbar
    ];
    let part = part(NO_COEFFICIENTS);
    for (channel, cases) in [(DIFFERENTIAL, differential), (Channel::Absolute, absolute)] {
        let mut auav = configured(&part, channel);
        for (fraction, accepted) in cases {
            let count = (fraction * span) as u32;
            set_result(&part, channel.address(), count, 7_576_807);
            let result = auav.measure(&mut part.delay(), Command::Single);
            if accepted {
                assert!(result.is_ok(), "{channel:?} {fraction}: {result:?}");
            } else {
                assert_eq!(result, Err(Error::OutOfRange), "{channel:?} {fraction}");
            }
        }
    }
}

/// A pressure or a temperature that is not finite is refused.
/// @relation(SPH-LIB-DEV-076, scope=function, role=Verifies)
#[test]
fn check_refuses_a_value_that_is_not_finite() {
    for channel in [DIFFERENTIAL, Channel::Absolute] {
        let good_pressure = if channel == DIFFERENTIAL {
            100.0
        } else {
            100_000.0
        };
        let good = Sample::new(channel, good_pressure, 20.0);
        assert_eq!(check(channel, good), Ok(good));
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let pressure = Sample::new(channel, bad, 20.0);
            let temperature = Sample::new(channel, good_pressure, bad);
            assert_eq!(check(channel, pressure), Err(Rejection::OutOfRange));
            assert_eq!(check(channel, temperature), Err(Rejection::OutOfRange));
        }
    }
}

/// `measure` waits at least the maximum data update time of the command before the data read, on
/// each channel and for each command (page 3).
/// @relation(SPH-LIB-DEV-073, scope=function, role=Verifies)
#[test]
fn measure_waits_the_maximum_data_update_time() {
    let part = part(GOLDEN_WORDS);
    for channel in [DIFFERENTIAL, Channel::Absolute] {
        let mut auav = configured(&part, channel);
        for command in Command::ALL {
            part.clear_events();
            auav.measure(&mut part.delay(), command).expect("a sample");
            let events = part.events();
            assert_eq!(ops(&events), [Op::Write(command.byte()), Op::Read(7)]);
            let waited = events[1].at_ns - events[0].at_ns;
            let minimum = u64::from(channel.update_time_max_us(command)) * 1000;
            assert!(waited >= minimum, "{channel:?} {command:?}: {waited} ns");
        }
    }
}

/// A part that is still busy after the maximum data update time gives an error from `measure`.
/// @relation(SPH-LIB-DEV-073, scope=function, role=Verifies)
#[test]
fn measure_reports_a_part_that_stays_busy() {
    let part = part(GOLDEN_WORDS);
    let mut auav = configured(&part, DIFFERENTIAL);
    part.set(DIFFERENTIAL_ADDRESS, |c| c.busy_replies_per_command = 1);
    assert_eq!(
        auav.measure(&mut part.delay(), Command::Average8),
        Err(Error::StillBusy)
    );
}

/// The driver writes only the bytes of tables 1 and 3 over a full life: configure, each command,
/// status reads, health and the reads of samples, on both channels. The model fails the test on
/// any other byte; this test checks the record as well.
/// @relation(SPH-LIB-DEV-075, scope=function, role=Verifies)
#[test]
fn driver_writes_only_the_commands_of_tables_1_and_3() {
    let part = part(GOLDEN_WORDS);
    let mut delay = part.delay();
    for channel in [DIFFERENTIAL, Channel::Absolute] {
        let mut auav = Auav::new(part.clone(), channel);
        let _ = auav.probe().expect("probe");
        auav.configure(&mut delay).expect("configure");
        for command in Command::ALL {
            auav.health().expect("health");
            auav.measure(&mut delay, command).expect("measure");
        }
    }
    for channel in [DIFFERENTIAL, Channel::Absolute] {
        let addresses = channel.coefficient_addresses();
        for byte in part.writes(channel.address()) {
            let command = Command::ALL.iter().any(|c| c.byte() == byte);
            assert!(command || addresses.contains(&byte), "0x{byte:02X}");
        }
    }
}

/// The model of the part fails the test on a byte that tables 1 and 3 do not give: here 0xF0, the
/// status command of the SPI interface, which the I2C interface does not have.
#[test]
#[should_panic(expected = "undocumented command 0xF0")]
fn model_fails_on_an_undocumented_command() {
    let mut part = part(GOLDEN_WORDS);
    let _ = part.write(DIFFERENTIAL_ADDRESS, &[0xF0]);
}

/// The model of the part fails the test on an EEPROM address of the other channel: 0x37 is a word
/// of the absolute channel only.
#[test]
#[should_panic(expected = "undocumented command 0x37")]
fn model_fails_on_an_address_of_the_other_channel() {
    let mut part = part(GOLDEN_WORDS);
    let _ = part.write(DIFFERENTIAL_ADDRESS, &[0x37]);
}

/// The model of the part fails the test on a memory data read less than 2 ms after its request.
#[test]
#[should_panic(expected = "after its request")]
fn model_fails_on_a_memory_read_that_comes_too_early() {
    let mut part = part(GOLDEN_WORDS);
    let mut delay = part.delay();
    let mut bytes = [0u8; 7];
    part.write(DIFFERENTIAL_ADDRESS, &[0xAA]).expect("write");
    delay.delay_us(11_000);
    part.read(DIFFERENTIAL_ADDRESS, &mut bytes).expect("read");
    part.write(DIFFERENTIAL_ADDRESS, &[0x2B]).expect("write");
    delay.delay_us(1_999);
    let _ = part.read(DIFFERENTIAL_ADDRESS, &mut bytes[..3]);
}

/// The model of the part fails the test on a first data read 10 ms or less after the first
/// Start-Single command.
#[test]
#[should_panic(expected = "first data read")]
fn model_fails_on_a_first_reading_that_comes_too_early() {
    let mut part = part(GOLDEN_WORDS);
    let mut delay = part.delay();
    let mut bytes = [0u8; 7];
    part.write(ABSOLUTE_ADDRESS, &[0xAA]).expect("write");
    delay.delay_us(10_000);
    let _ = part.read(ABSOLUTE_ADDRESS, &mut bytes);
}

/// A bus error is reported, and the driver holds no coefficient after a failed `configure`.
/// @relation(SPH-LIB-DEV-072, scope=function, role=Verifies)
#[test]
fn bus_error_is_reported() {
    let part = part(GOLDEN_WORDS);
    let mut auav = Auav::new(part.clone(), DIFFERENTIAL);
    part.set(DIFFERENTIAL_ADDRESS, |c| c.failed_accesses = 1);
    let nack = ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address);
    assert_eq!(auav.probe(), Err(Error::Bus(nack)));
    let mut auav = configured(&part, DIFFERENTIAL);
    part.set(DIFFERENTIAL_ADDRESS, |c| c.failed_accesses = 1);
    assert_eq!(auav.start(Command::Single), Err(Error::Bus(nack)));
    part.set(DIFFERENTIAL_ADDRESS, |c| c.failed_accesses = 5);
    assert_eq!(auav.configure(&mut part.delay()), Err(Error::Bus(nack)));
    assert_eq!(auav.coefficients(), None);
}

/// The data read decodes the status, then the pressure and the temperature, each 24 bits with the
/// most significant byte first (page 11, table 5).
/// @relation(SPH-LIB-DEV-070, scope=function, role=Verifies)
#[test]
fn data_read_decodes_table_5() {
    let raw = decode(&[0x50, 0x12, 0x34, 0x56, 0xAB, 0xCD, 0xEF]);
    assert_eq!(
        raw,
        Raw {
            status: 0x50,
            pressure: 0x12_3456,
            temperature: 0xAB_CDEF,
        }
    );
}

/// The full-scale count of the AUAV-L10D gives its full scale in pascals, 2490.889 Pa.
/// @relation(SPH-LIB-DEV-074, scope=function, role=Verifies)
#[test]
fn the_full_scale_count_gives_2490_889_pa() {
    let part = Part::new(DifferentialRange::L10D, NO_COEFFICIENTS);
    let channel = Channel::Differential(DifferentialRange::L10D);
    let mut auav = configured(&part, channel);
    // 0x800000 + 0.4 · 2²⁴ is the full-scale count (page 3).
    set_result(&part, DIFFERENTIAL_ADDRESS, 0xE6_6666, 7_576_807);
    let sample = auav
        .measure(&mut part.delay(), Command::Single)
        .expect("a sample");
    assert_near(
        f64::from(sample.pressure_pascals()),
        2_490.889_1,
        0.01,
        "full scale of the L10D",
    );
}
