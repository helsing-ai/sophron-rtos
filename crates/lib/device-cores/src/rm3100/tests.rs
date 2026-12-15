// @relation(SPH-LIB-DEV-077, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use embedded_hal::i2c::ErrorKind;
use model::{Part, Read, Write, MODEL_REVID};

// A model of the part on the bus, from the user manual.
mod model;

/// The three bytes of a count, MSB first, as the part sends them.
fn bytes(counts: i32) -> [u8; RESULT_LEN] {
    let [_, b2, b1, b0] = counts.to_be_bytes();
    [b2, b1, b0]
}

/// The nine bytes of the registers MX to MZ for three counts.
fn registers(x: i32, y: i32, z: i32) -> [u8; RESULTS_LEN] {
    let [x2, x1, x0] = bytes(x);
    let [y2, y1, y0] = bytes(y);
    let [z2, z1, z0] = bytes(z);
    [x2, x1, x0, y2, y1, y0, z2, z1, z0]
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn sign_extension_gives_the_exact_counts() {
    let vectors: [([u8; 3], i32); 9] = [
        ([0x00, 0x00, 0x00], 0),
        ([0x00, 0x00, 0x01], 1),
        ([0xFF, 0xFF, 0xFF], -1),
        ([0x00, 0x00, 0x4B], 75),
        ([0xFF, 0xFF, 0xB5], -75),
        ([0x00, 0xEA, 0x60], 60_000),
        ([0xFF, 0x15, 0xA0], -60_000),
        ([0x7F, 0xFF, 0xFF], COUNTS_MAX),
        ([0x80, 0x00, 0x00], COUNTS_MIN),
    ];
    for (raw, expected) in vectors {
        assert_eq!(extend_sign(raw), expected, "bytes {raw:02X?}");
    }
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn seventy_five_counts_are_one_microtesla() {
    let sample = decode(&registers(75, -75, 150)).expect("a field in range decodes");
    assert_eq!(sample.magnetic_field_microtesla, [1.0, -1.0, 2.0]);
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn bytes_map_to_axes_in_the_order_x_y_z_with_no_sign_change() {
    let sample = decode(&registers(7_500, -15_000, 22_500)).expect("a field in range decodes");
    assert_eq!(sample.magnetic_field_microtesla, [100.0, -200.0, 300.0]);
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn a_field_of_exactly_the_range_limit_decodes() {
    let sample = decode(&registers(60_000, -60_000, 0)).expect("the limit is in range");
    assert_eq!(sample.magnetic_field_microtesla, [800.0, -800.0, 0.0]);
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn a_field_beyond_the_range_limit_is_refused_with_its_axes() {
    assert_eq!(
        decode(&registers(60_001, 0, 0)),
        Err(DecodeError::OutOfRange)
    );
    assert_eq!(
        decode(&registers(0, -60_001, 0)),
        Err(DecodeError::OutOfRange)
    );
    assert_eq!(
        decode(&registers(60_001, 0, -60_001)),
        Err(DecodeError::OutOfRange)
    );
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn a_count_at_a_limit_of_the_format_is_saturation() {
    assert_eq!(
        decode(&registers(COUNTS_MAX, 0, 0)),
        Err(DecodeError::Saturated { channels: AXIS_X })
    );
    assert_eq!(
        decode(&registers(0, COUNTS_MIN, 0)),
        Err(DecodeError::Saturated { channels: AXIS_Y })
    );
    assert_eq!(
        decode(&registers(COUNTS_MIN, 0, COUNTS_MAX)),
        Err(DecodeError::Saturated {
            channels: AXIS_X | AXIS_Z
        })
    );
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn saturation_takes_precedence_over_an_axis_out_of_range() {
    assert_eq!(
        decode(&registers(60_001, COUNTS_MIN, 0)),
        Err(DecodeError::Saturated { channels: AXIS_Y })
    );
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn a_count_next_to_a_format_limit_is_out_of_range_not_saturation() {
    assert_eq!(
        decode(&registers(COUNTS_MAX - 1, 0, 0)),
        Err(DecodeError::OutOfRange)
    );
    assert_eq!(
        decode(&registers(0, COUNTS_MIN + 1, 0)),
        Err(DecodeError::OutOfRange)
    );
}

const NS_PER_MS: u64 = 1_000_000;
const PUBLISH_PERIOD_MS: u32 = 40;

fn setup() -> (Rm3100<Part>, Part) {
    let part = Part::new();
    (Rm3100::new(part.clone(), ADDRESS), part)
}

fn configured() -> (Rm3100<Part>, Part) {
    let (mut driver, part) = setup();
    driver
        .configure(&mut part.delay())
        .expect("a power-up part configures");
    (driver, part)
}

// The part reports each action that the manual forbids. A test that ends with one fails.
fn assert_no_violation(part: &Part) {
    let violations = part.state().violations.clone();
    assert!(
        violations.is_empty(),
        "the driver broke the manual: {violations:?}"
    );
}

fn write(reg: u8, data: &[u8]) -> Write {
    Write {
        reg,
        data: data.to_vec(),
    }
}

fn read(reg: u8, len: usize) -> Read {
    Read { reg, len }
}

fn advance_ms(part: &Part, ms: u64) {
    part.state().advance_ns(ms * NS_PER_MS);
}

// The writes that `configure` makes, in order.
fn configure_writes() -> Vec<Write> {
    vec![
        write(REG_CMM, &[CMM_STOP]),
        write(REG_CCX, &[0x00, 0xC8, 0x00, 0xC8, 0x00, 0xC8]),
        write(REG_TMRC, &[TMRC_75_HZ]),
        write(REG_CMM, &[CMM_CONTINUOUS_3_AXES]),
    ]
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn probe_gives_revid_from_one_burst_with_hshake_and_writes_nothing() {
    let (mut driver, part) = setup();
    assert_eq!(driver.probe().expect("probe"), MODEL_REVID);
    let state = part.state();
    assert_eq!(state.reads, vec![read(REG_HSHAKE, 2)]);
    assert!(state.writes.is_empty());
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn probe_gives_whatever_revid_the_part_reports() {
    let (mut driver, part) = setup();
    for revid in [0x00, 0x22, 0xFF] {
        part.state().set_revid(revid);
        assert_eq!(driver.probe().expect("probe"), revid);
    }
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn probe_refuses_a_handshake_that_breaks_the_register_layout() {
    // Bit 7 set, bit 3 clear, bit 2 set, DRC1 clear, DRC0 clear, and a bus that reads all zeros or
    // all ones.
    for handshake in [0x00, 0xFF, 0x9B, 0x13, 0x1F, 0x19, 0x0A, 0x1A] {
        let (mut driver, part) = setup();
        part.state().set_handshake(handshake);
        assert_eq!(
            driver.probe(),
            Err(Error::WrongIdentity { handshake }),
            "HSHAKE {handshake:#04x}"
        );
    }
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn probe_accepts_each_nack_cause_in_handshake() {
    let (mut driver, part) = setup();
    // The NACK bits 4 to 6 vary.
    for handshake in [0x0B, 0x1B, 0x2B, 0x4B, 0x7B] {
        part.state().set_handshake(handshake);
        assert!(driver.probe().is_ok(), "HSHAKE {handshake:#04x}");
    }
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn configure_writes_the_cycle_counts_tmrc_and_cmm_in_this_order() {
    let (_driver, part) = configured();
    let state = part.state();
    assert_eq!(state.writes, configure_writes());
    assert!(state.continuous);
    assert_eq!(state.register(REG_TMRC), TMRC_75_HZ);
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn configure_starts_continuous_mode_on_three_axes_with_drdy_after_all_three() {
    let (_driver, part) = configured();
    assert_eq!(CMM_CONTINUOUS_3_AXES, 0x71);
    assert_eq!(
        part.state().register(REG_CMM),
        CMM_CMZ | CMM_CMY | CMM_CMX | CMM_START
    );
    assert_eq!(part.state().register(REG_CMM) & CMM_DRDM_ANY_AXIS, 0);
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn configure_reads_each_cycle_count_and_tmrc_back_and_never_cmm() {
    let (_driver, part) = configured();
    let state = part.state();
    assert_eq!(
        state.reads,
        vec![read(REG_HSHAKE, 2), read(REG_CCX, 6), read(REG_TMRC, 1)]
    );
    assert!(state.violations.is_empty(), "{:?}", state.violations);
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_cycle_count_that_does_not_read_back_and_stays_off() {
    for reg in [
        REG_CCX + 1,
        REG_CCY + 1,
        REG_CCZ + 1,
        REG_CCX,
        REG_CCY,
        REG_CCZ,
    ] {
        let (mut driver, part) = setup();
        part.state().stuck.push((reg, 0x64));
        assert_eq!(
            driver.configure(&mut part.delay()),
            Err(Error::ReadBackMismatch),
            "register {reg:#04x}"
        );
        assert!(!part.state().continuous, "register {reg:#04x}");
        assert_eq!(driver.read(), Err(Error::NotConfigured));
    }
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_tmrc_that_does_not_read_back_and_stays_off() {
    let (mut driver, part) = setup();
    part.state().stuck.push((REG_TMRC, TMRC_DEFAULT));
    assert_eq!(
        driver.configure(&mut part.delay()),
        Err(Error::ReadBackMismatch)
    );
    assert!(!part.state().continuous);
    assert_eq!(driver.health(), Err(Error::NotConfigured));
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn configure_writes_nothing_to_a_part_that_fails_the_identity_check() {
    let (mut driver, part) = setup();
    part.state().set_handshake(0xFF);
    assert_eq!(
        driver.configure(&mut part.delay()),
        Err(Error::WrongIdentity { handshake: 0xFF })
    );
    assert!(part.state().writes.is_empty());
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn configure_reports_a_bus_error_at_each_step_and_is_then_not_configured() {
    let (_driver, reference) = configured();
    let steps = reference.state().transactions;
    for step in 1..=steps {
        let (mut driver, part) = setup();
        part.state().fail_transaction = Some(step);
        assert_eq!(
            driver.configure(&mut part.delay()),
            Err(Error::Bus(ErrorKind::Bus)),
            "step {step}"
        );
        assert_eq!(driver.read(), Err(Error::NotConfigured), "step {step}");
    }
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn configure_run_again_gives_the_same_state() {
    let (mut driver, part) = configured();
    let first = part.state().register(REG_CMM);
    driver
        .configure(&mut part.delay())
        .expect("a running part configures again");
    assert_eq!(part.state().register(REG_CMM), first);
    assert!(part.state().continuous);
    assert_no_violation(&part);
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn health_reads_only_cycle_counts_and_tmrc_and_writes_nothing() {
    let (mut driver, part) = configured();
    let (reads, writes) = {
        let state = part.state();
        (state.reads.len(), state.writes.len())
    };
    driver.health().expect("a configured part is healthy");
    let state = part.state();
    assert_eq!(state.reads[reads..], [read(REG_CCX, 6), read(REG_TMRC, 1)]);
    assert_eq!(state.writes.len(), writes);
    assert!(state.continuous, "health must not stop continuous mode");
    assert!(state.violations.is_empty(), "{:?}", state.violations);
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn health_finds_a_part_that_went_back_to_its_power_up_registers() {
    let (mut driver, part) = configured();
    part.state().power_cycle();
    assert_eq!(driver.health(), Err(Error::ConfigurationLost));
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn health_finds_a_changed_cycle_count_on_each_axis() {
    for reg in [
        REG_CCX + 1,
        REG_CCY + 1,
        REG_CCZ + 1,
        REG_CCX,
        REG_CCY,
        REG_CCZ,
    ] {
        let (mut driver, part) = configured();
        part.state().force_register(reg, 0x64);
        assert_eq!(
            driver.health(),
            Err(Error::ConfigurationLost),
            "register {reg:#04x}"
        );
    }
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn health_and_read_refuse_before_configure_and_use_no_bus() {
    let (mut driver, part) = setup();
    assert_eq!(driver.health(), Err(Error::NotConfigured));
    assert_eq!(driver.read(), Err(Error::NotConfigured));
    assert_eq!(part.state().transactions, 0);
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn read_gives_none_when_drdy_is_clear_and_reads_only_status() {
    let (mut driver, part) = configured();
    part.state().status_noise = !STATUS_DRDY;
    let reads = part.state().reads.len();
    assert_eq!(driver.read(), Ok(None));
    assert_eq!(part.state().reads[reads..], [read(REG_STATUS, 1)]);
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn read_gives_the_field_from_one_nine_byte_burst_when_drdy_is_set() {
    let (mut driver, part) = configured();
    part.state().counts = [75, -75, 150];
    advance_ms(&part, 14);
    let reads = part.state().reads.len();
    let sample = driver.read().expect("read").expect("a new sample");
    assert_eq!(sample.magnetic_field_microtesla, [1.0, -1.0, 2.0]);
    assert_eq!(
        part.state().reads[reads..],
        [read(REG_STATUS, 1), read(REG_MX, 9)]
    );
    assert_no_violation(&part);
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn read_gives_each_sample_one_time() {
    let (mut driver, part) = configured();
    advance_ms(&part, 14);
    assert!(driver.read().expect("read").is_some());
    assert_eq!(driver.read(), Ok(None));
    assert_no_violation(&part);
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn read_gives_x_y_z_with_no_rotation_and_no_sign_change() {
    let (mut driver, part) = configured();
    part.state().counts = [7_500, -15_000, 22_500];
    advance_ms(&part, 14);
    let sample = driver.read().expect("read").expect("a new sample");
    assert_eq!(sample.magnetic_field_microtesla, [100.0, -200.0, 300.0]);
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn read_refuses_a_field_outside_800_microtesla() {
    let (mut driver, part) = configured();
    part.state().counts = [0, 0, -60_001];
    advance_ms(&part, 14);
    assert_eq!(driver.read(), Err(Error::OutOfRange));
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn read_refuses_a_count_at_the_limit_of_the_24_bit_format_as_saturation() {
    for (counts, axes) in [
        ([8_388_607, 0, 0], AXIS_X),
        ([0, -8_388_608, 0], AXIS_Y),
        ([0, 0, 8_388_607], AXIS_Z),
    ] {
        let (mut driver, part) = configured();
        part.state().counts = counts;
        advance_ms(&part, 14);
        assert_eq!(
            driver.read(),
            Err(Error::Saturated { channels: axes }),
            "counts {counts:?}"
        );
    }
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn read_reports_a_bus_error_on_the_status_and_on_the_results() {
    // Each read is a write of the register number and a read: two transactions.
    for step in 1..=4 {
        let (mut driver, part) = configured();
        advance_ms(&part, 14);
        let transactions = part.state().transactions;
        part.state().fail_transaction = Some(transactions + step);
        assert_eq!(
            driver.read(),
            Err(Error::Bus(ErrorKind::Bus)),
            "step {step}"
        );
    }
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn each_period_of_a_25_hz_publisher_holds_a_new_sample_also_when_the_part_runs_slow() {
    // The rate of the part has a tolerance of about 7 % at one standard deviation (section 5.2.1).
    // 114 % is two standard deviations slow. Two samples in each period mean that a poll that
    // comes at any time in the period finds a sample that is less than one interval old.
    for interval_percent in [100, 107, 114] {
        let (mut driver, part) = configured();
        part.state().interval_percent = interval_percent;
        for period in 0..50 {
            let before = part.state().measurements;
            advance_ms(&part, u64::from(PUBLISH_PERIOD_MS));
            let new = part.state().measurements - before;
            assert!(
                new >= 2,
                "period {period} at {interval_percent} %: {new} samples"
            );
            assert!(driver.read().expect("read").is_some(), "period {period}");
        }
        driver.health().expect("health between the samples");
        assert!(part.state().continuous);
        assert_no_violation(&part);
    }
}

/// @relation(SPH-LIB-DEV-079, scope=function, role=Verifies)
#[test]
fn the_chosen_rate_is_below_the_limit_of_the_cycle_count_of_200() {
    // Table 5-4 gives about 13 ms for TMRC 0x95. Table 3-1 gives 440 Hz for one axis at a cycle
    // count of 200, so a 3-axis cycle takes at least 3 / 440 Hz = 6.8 ms and the part does not
    // raise the interval above the request.
    assert_eq!(TMRC_75_HZ, 0x95);
    assert_eq!(CYCLE_COUNT, 200);
    let (_driver, part) = configured();
    let interval_ns = part.state().update_interval_ns();
    assert_eq!(interval_ns, 13 * NS_PER_MS);
}

fn self_test_writes() -> Vec<Write> {
    let mut writes = vec![
        write(REG_CMM, &[CMM_STOP]),
        write(REG_BIST, &[BIST_RUN]),
        write(REG_POLL, &[POLL_3_AXES]),
        write(REG_POLL, &[POLL_NONE]),
        write(REG_BIST, &[BIST_RESTORE]),
    ];
    writes.extend(configure_writes());
    writes
}

/// @relation(SPH-LIB-DEV-080, scope=function, role=Verifies)
#[test]
fn self_test_runs_the_sequence_of_the_manual_and_configures_the_part_again() {
    let (mut driver, part) = configured();
    let (mut delay, before) = (part.delay(), part.state().writes.len());
    driver.self_test(&mut delay).expect("a good part passes");
    let state = part.state();
    assert_eq!(state.writes[before..], self_test_writes());
    assert_eq!(state.waits_ns, vec![10_000_000]);
    assert!(state.continuous);
    assert!(state.violations.is_empty(), "{:?}", state.violations);
}

/// @relation(SPH-LIB-DEV-080, scope=function, role=Verifies)
#[test]
fn self_test_writes_the_bist_value_of_figure_5_1() {
    assert_eq!(BIST_RUN, 0x8F);
    assert_eq!(BIST_RUN, BIST_STE | BIST_BW_4_CYCLES | BIST_BP_4_PERIODS);
    assert_eq!(POLL_3_AXES, 0x70);
}

/// @relation(SPH-LIB-DEV-080, scope=function, role=Verifies)
#[test]
fn self_test_leaves_the_part_as_configure_left_it() {
    let (mut driver, part) = configured();
    let mut delay = part.delay();
    driver.self_test(&mut delay).expect("a good part passes");
    driver.health().expect("configured after the test");
    assert_eq!(part.state().register(REG_BIST), BIST_RESTORE);
    assert_eq!(part.state().register(REG_POLL), 0);
    advance_ms(&part, 14);
    assert!(driver.read().expect("read").is_some());
    assert_no_violation(&part);
}

/// @relation(SPH-LIB-DEV-080, scope=function, role=Verifies)
#[test]
fn self_test_works_on_a_part_that_was_never_configured() {
    let (mut driver, part) = setup();
    let mut delay = part.delay();
    driver.self_test(&mut delay).expect("a good part passes");
    assert!(part.state().continuous);
    driver.health().expect("configured after the test");
    assert_no_violation(&part);
}

/// @relation(SPH-LIB-DEV-080, scope=function, role=Verifies)
#[test]
fn self_test_refuses_each_axis_whose_oscillator_failed_and_configures_the_part_again() {
    for (ok, axes) in [
        (BIST_YOK | BIST_ZOK, AXIS_X),
        (BIST_XOK | BIST_ZOK, AXIS_Y),
        (BIST_XOK | BIST_YOK, AXIS_Z),
        (BIST_ZOK, AXIS_X | AXIS_Y),
        (0, AXIS_X | AXIS_Y | AXIS_Z),
    ] {
        let (mut driver, part) = configured();
        part.state().bist_ok = ok;
        let mut delay = part.delay();
        assert_eq!(
            driver.self_test(&mut delay),
            Err(Error::SelfTestFailed { channels: axes })
        );
        assert!(part.state().continuous, "axes {axes:#05b}");
        driver.health().expect("configured after a failed test");
        assert_no_violation(&part);
    }
}

/// @relation(SPH-LIB-DEV-080, scope=function, role=Verifies)
#[test]
fn self_test_refuses_a_result_with_ste_clear_because_the_manual_calls_it_invalid() {
    let (mut driver, part) = configured();
    part.state().bist_keeps_ste = false;
    let mut delay = part.delay();
    assert_eq!(driver.self_test(&mut delay), Err(Error::SelfTestInvalid));
    assert!(part.state().continuous);
    assert_no_violation(&part);
}

/// @relation(SPH-LIB-DEV-080, scope=function, role=Verifies)
#[test]
fn self_test_gives_up_when_drdy_does_not_rise_and_configures_the_part_again() {
    let (mut driver, part) = configured();
    part.state().bist_duration_ns = 100 * NS_PER_MS;
    let mut delay = part.delay();
    assert_eq!(driver.self_test(&mut delay), Err(Error::NotReady));
    let state = part.state();
    // The wait of the figure, then ten waits between eleven reads, up to 20 ms in all.
    let mut expected = vec![10_000_000];
    expected.extend([1_000_000; 10]);
    assert_eq!(state.waits_ns, expected);
    assert!(state.continuous);
    assert!(state.violations.is_empty(), "{:?}", state.violations);
}

/// @relation(SPH-LIB-DEV-080, scope=function, role=Verifies)
#[test]
fn self_test_accepts_a_part_that_ends_the_test_late_but_in_time() {
    let (mut driver, part) = configured();
    part.state().bist_duration_ns = 13 * NS_PER_MS;
    let mut delay = part.delay();
    driver
        .self_test(&mut delay)
        .expect("the test ends in the polling time");
    assert_eq!(
        part.state().waits_ns,
        vec![10_000_000, 1_000_000, 1_000_000, 1_000_000]
    );
    assert_no_violation(&part);
}

/// A part that ends the test at its maximum time, 20 ms, passes: the last read follows the last
/// wait. A part that ends it later gives `NotReady`.
/// @relation(SPH-LIB-DEV-080, scope=function, role=Verifies)
#[test]
fn self_test_accepts_a_part_that_ends_the_test_at_its_maximum_time() {
    let (mut driver, part) = configured();
    part.state().bist_duration_ns = u64::from(BIST_MAX_MS) * NS_PER_MS;
    let mut delay = part.delay();
    driver
        .self_test(&mut delay)
        .expect("the test ends at its maximum time");
    let waited: u32 = part.state().waits_ns.iter().sum();
    assert_eq!(waited, 20_000_000);
    let (mut driver, part) = configured();
    part.state().bist_duration_ns = u64::from(BIST_MAX_MS) * NS_PER_MS + 1;
    let mut delay = part.delay();
    assert_eq!(driver.self_test(&mut delay), Err(Error::NotReady));
    assert_no_violation(&part);
}

/// @relation(SPH-LIB-DEV-080, scope=function, role=Verifies)
#[test]
fn self_test_writes_nothing_to_a_part_that_fails_the_identity_check() {
    let (mut driver, part) = setup();
    part.state().set_handshake(0x00);
    let mut delay = part.delay();
    assert_eq!(
        driver.self_test(&mut delay),
        Err(Error::WrongIdentity { handshake: 0x00 })
    );
    assert!(part.state().writes.is_empty());
}

/// A bus error at each step of the self-test gives an error. When the write that stops continuous
/// mode fails, the restore writes POLL while continuous mode runs, and the part refuses it: that
/// step is the only one that the model records as a violation.
/// @relation(SPH-LIB-DEV-080, scope=function, role=Verifies)
#[test]
fn self_test_reports_a_bus_error_at_each_step() {
    let steps = {
        let (mut driver, part) = configured();
        let before = part.state().transactions;
        let mut delay = part.delay();
        driver.self_test(&mut delay).expect("a good part passes");
        let after = part.state().transactions;
        (before, after)
    };
    // The probe is a write of the register number and a read; the stop of continuous mode follows.
    let stop_step = steps.0 + 3;
    for step in steps.0 + 1..=steps.1 {
        let (mut driver, part) = configured();
        part.state().fail_transaction = Some(step);
        let mut delay = part.delay();
        assert!(driver.self_test(&mut delay).is_err(), "step {step}");
        let violations = part.state().violations.len();
        assert_eq!(violations != 0, step == stop_step, "step {step}");
    }
}

/// A failed test gives its own error when a write of the restore then fails, so a bus error does
/// not hide a failed sensor coil.
/// @relation(SPH-LIB-DEV-080, scope=function, role=Verifies)
#[test]
fn self_test_gives_the_failed_test_when_the_restore_fails() {
    let restore_steps = {
        let (mut driver, part) = configured();
        part.state().bist_ok = 0;
        let mut delay = part.delay();
        let _failed = driver.self_test(&mut delay);
        let after = part.state().transactions;
        // The restore is the write of POLL, the write of BIST, then the transactions of `configure`.
        let (mut fresh, fresh_part) = setup();
        fresh.configure(&mut fresh_part.delay()).expect("configure");
        let configure = fresh_part.state().transactions;
        (after - configure - 1, after)
    };
    for step in restore_steps.0..=restore_steps.1 {
        let (mut driver, part) = configured();
        part.state().bist_ok = 0;
        part.state().fail_transaction = Some(step);
        let mut delay = part.delay();
        assert_eq!(
            driver.self_test(&mut delay),
            Err(Error::SelfTestFailed {
                channels: AXIS_X | AXIS_Y | AXIS_Z
            }),
            "step {step}"
        );
    }
}

/// A sample that continuous mode latched before the self-test does not end the test: the writes
/// before the test clear DRDY, so a part that never ends the test gives `NotReady`.
/// @relation(SPH-LIB-DEV-078, SPH-LIB-DEV-080, scope=function, role=Verifies)
#[test]
fn self_test_does_not_take_a_stale_drdy_as_the_end_of_the_test() {
    let (mut driver, part) = configured();
    advance_ms(&part, 14);
    part.state().bist_duration_ns = 100 * NS_PER_MS;
    let mut delay = part.delay();
    assert_eq!(driver.self_test(&mut delay), Err(Error::NotReady));
    assert_no_violation(&part);
}

/// A sample that the part latched before `configure` does not come as a new sample after it: the
/// writes of `configure` clear DRDY.
/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn configure_drops_a_sample_latched_before_it() {
    let (mut driver, part) = configured();
    advance_ms(&part, 14);
    driver
        .configure(&mut part.delay())
        .expect("a running part configures again");
    assert_eq!(driver.read(), Ok(None));
    assert_no_violation(&part);
}

/// The model takes the CMM value 0x79 of the examples of sections 5.7.2 and 5.8.3, which sets
/// bit 3, as the manual reserves only bits 7 and 1. The meaning of bit 3 is open, so the model
/// does not settle the choice of 0x71 against 0x79.
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn model_accepts_the_cmm_value_of_the_manual_examples() {
    let mut part = Part::new();
    part.write(ADDRESS, &[REG_CMM, 0x79])
        .expect("the manual example starts continuous mode");
    assert!(part.state().continuous);
    assert_no_violation(&part);
    assert!(part
        .write(ADDRESS, &[REG_CMM, 0x80 | CMM_START | CMM_CMX])
        .is_err());
    assert!(part
        .write(ADDRESS, &[REG_CMM, 0x02 | CMM_START | CMM_CMX])
        .is_err());
}

/// @relation(SPH-LIB-DEV-080, scope=function, role=Verifies)
#[test]
fn self_test_does_not_write_to_poll_while_continuous_mode_runs() {
    // The model refuses a write to POLL in continuous mode, so a violation shows the fault.
    let (mut driver, part) = configured();
    assert!(part.state().continuous);
    let mut delay = part.delay();
    driver.self_test(&mut delay).expect("a good part passes");
    assert_no_violation(&part);
}

/// @relation(SPH-LIB-DEV-078, scope=function, role=Verifies)
#[test]
fn the_driver_writes_only_registers_that_the_manual_lets_the_host_write() {
    // The model refuses a write to a read-only, undefined or reserved register.
    let (mut driver, part) = setup();
    let mut delay = part.delay();
    driver.configure(&mut part.delay()).expect("configure");
    driver.self_test(&mut delay).expect("self test");
    driver
        .configure(&mut part.delay())
        .expect("configure again");
    assert_no_violation(&part);
}

/// The bytes that an action puts on the wire, the address byte of each operation included.
fn wire_bytes_of<T>(part: &Part, action: impl FnOnce() -> T) -> usize {
    let before = part.state().wire_bytes;
    let _result = action();
    let after = part.state().wire_bytes;
    after - before
}

/// The bytes on the wire and the waits of each function are those of the blocking time table of
/// the module documentation.
/// @relation(SPH-LIB-DEV-037, scope=function, role=Verifies)
#[test]
fn the_wire_bytes_of_each_function_match_the_blocking_time_table() {
    let (mut driver, part) = setup();
    let probe = wire_bytes_of(&part, || driver.probe().expect("probe"));
    assert_eq!(probe, 5);
    let configure = wire_bytes_of(&part, || {
        driver.configure(&mut part.delay()).expect("configure")
    });
    assert_eq!(configure, 35);
    advance_ms(&part, 14);
    let health = wire_bytes_of(&part, || driver.health().expect("health"));
    assert_eq!(health, 13);
    let read = wire_bytes_of(&part, || driver.read().expect("read"));
    assert_eq!(read, 16);
    // The worst case of the self test is a part whose DRDY does not rise: eleven reads of BIST.
    part.state().bist_duration_ns = 100 * NS_PER_MS;
    let mut delay = part.delay();
    let self_test = wire_bytes_of(&part, || {
        assert_eq!(driver.self_test(&mut delay), Err(Error::NotReady));
    });
    assert_eq!(self_test, 110);
    let waits_ns: u32 = part.state().waits_ns.iter().sum();
    assert_eq!(waits_ns, 20_000_000);
}
