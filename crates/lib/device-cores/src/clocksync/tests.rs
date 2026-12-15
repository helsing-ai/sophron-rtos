// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// A companion clock: an offset from the local clock, running at its own rate.
struct Companion {
    /// Companion time at local time zero.
    offset_us: i64,
    /// How much faster the companion counts, in parts per million.
    rate_ppm: i64,
}

impl Companion {
    /// What the companion's clock reads at local time `local_us`.
    fn at(&self, local_us: u64) -> u64 {
        let l = local_us as i64;
        (l + self.offset_us + l * self.rate_ppm / 1_000_000).max(0) as u64
    }

    /// Deliver one message: stamped at `send_us` on the companion's clock, arriving
    /// `delay_us` later on the local clock.
    fn deliver(&self, sync: &mut ClockSync, send_us: u64, delay_us: u64) -> Event {
        sync.observe(self.at(send_us), send_us + delay_us)
    }

    /// How far the map is from the truth at local time `local_us`.
    fn error_us(&self, sync: &ClockSync, local_us: u64) -> i64 {
        sync.snapshot().at(local_us) as i64 - self.at(local_us) as i64
    }
}

/// A plausible bench: the companion booted an hour and a half before the node and
/// counts 30 ppm fast.
fn companion() -> Companion {
    Companion {
        offset_us: 5_400_000_000,
        rate_ppm: 30,
    }
}

/// Transport delay: a few hundred microseconds, with a slow queue every so often.
/// Only the pattern matters — the estimator is supposed to ignore all but the floor.
fn delay_us(step: u64) -> u64 {
    match step % 7 {
        0 => 4_800,
        3 => 1_100,
        _ => 320,
    }
}

/// Before any companion timestamp there is no map, and local time passes through
/// unchanged rather than being silently presented as the companion's.
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn unsynced_passes_bridge_time_through() {
    let c = ClockSync::new(Config::COMPANION);
    assert_eq!(c.state(), State::Unsynced);
    assert!(!c.healthy());
    assert_eq!(c.snapshot().at(123_456), 123_456);
    assert_eq!(c.snapshot().offset_us(123_456), 0);
}

/// The first observation anchors the map on it: one point carries an offset but no
/// rate, so the map starts flat.
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn the_first_observation_acquires() {
    let sim = companion();
    let mut c = ClockSync::new(Config::COMPANION);
    assert_eq!(sim.deliver(&mut c, 1_000_000, 320), Event::Acquired);
    assert_eq!(c.state(), State::Synced);
    assert_eq!(c.rate_ppb(), 0);
    // Anchored on the arrival, so the map reads the companion's stamp there, short
    // by exactly the delay it could not see.
    assert_eq!(sim.error_us(&c, 1_000_320), -320);
}

/// A drifting companion is tracked inside the required accuracy, and stays there:
/// this is what the rate estimate buys, since offset-only tracking would walk out
/// again between corrections.
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn a_drifting_companion_is_tracked_within_the_target() {
    let sim = companion();
    let mut c = ClockSync::new(Config::COMPANION);
    let mut worst = 0i64;
    // Ten minutes at 10 Hz. At 30 ppm the two clocks separate by 18 ms over it, so
    // an estimator that only ever corrected the offset could not pass this.
    for step in 0..6_000u64 {
        let send = step * 100_000;
        sim.deliver(&mut c, send, delay_us(step));
        // Judge only once the window has filled and the initial offset has closed.
        if send > 60_000_000 {
            worst = worst.max(sim.error_us(&c, send).abs());
        }
    }
    assert!(c.healthy(), "residual {} us", c.residual_us());
    assert!(
        worst <= TARGET_ACCURACY_US,
        "worst error {worst} us exceeds the {TARGET_ACCURACY_US} us target"
    );
    // The rate is recovered to within a part per million of the truth.
    assert!(
        (c.rate_ppb() as i64 - 30_000).abs() < 1_000,
        "rate {} ppb",
        c.rate_ppb()
    );
}

/// A delayed observation can only understate the offset, so it must not pull the
/// estimate down. Feeding the same clock through a badly queued link reaches the
/// same answer as through a clean one.
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn delayed_observations_do_not_pull_the_estimate() {
    let sim = companion();
    let mut clean = ClockSync::new(Config::COMPANION);
    let mut queued = ClockSync::new(Config::COMPANION);
    for step in 0..2_000u64 {
        let send = step * 100_000;
        sim.deliver(&mut clean, send, 320);
        // Same floor, but most messages are badly delayed.
        let d = if step % 11 == 0 { 320 } else { 40_000 };
        sim.deliver(&mut queued, send, d);
    }
    let at = 200_000_000;
    let spread = (clean.snapshot().at(at) as i64 - queued.snapshot().at(at) as i64).abs();
    assert!(
        spread <= TARGET_ACCURACY_US,
        "a queued link moved the estimate by {spread} us"
    );
}

/// A link congested enough that whole windows never see their floor degrades
/// gracefully: the estimate is no better than the delay it cannot see through, but
/// it stays anchored, keeps its rate, and does not read the congestion as a series
/// of discontinuities.
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn a_congested_link_degrades_rather_than_diverges() {
    let sim = companion();
    let mut c = ClockSync::new(Config::COMPANION);
    let mut worst = 0i64;
    for step in 0..3_000u64 {
        // A clean sample only twice a minute; everything else queues for 30 ms.
        let d = if step % 600 == 0 { 320 } else { 30_000 };
        sim.deliver(&mut c, step * 100_000, d);
        if step > 600 {
            worst = worst.max(sim.error_us(&c, step * 100_000).abs());
        }
    }
    assert_eq!(c.state(), State::Synced);
    assert_eq!(c.resyncs(), 0, "congestion was read as a discontinuity");
    // Bounded by the delay it is blind to, not diverging past it.
    assert!(worst <= 40_000, "worst error {worst} us");
}

/// A restart on either side moves the clock further than drift ever could, and it
/// stays moved — so once the excursion has outlasted its confirmation, the map goes
/// to meet it.
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn a_restart_is_followed_once_it_persists() {
    for jump in [60_000_000i64, -60_000_000i64] {
        let sim = companion();
        let mut c = ClockSync::new(Config::COMPANION);
        for step in 0..200u64 {
            sim.deliver(&mut c, step * 100_000, 320);
        }
        let before = c.resyncs();
        // The companion came back with its clock a minute away from where it was.
        let mut local = 20_100_000;
        let mut resynced = false;
        for _ in 0..60 {
            if c.observe((sim.at(local) as i64 + jump) as u64, local) == Event::Resynced {
                resynced = true;
                break;
            }
            local += 100_000;
        }
        assert!(resynced, "a persistent {jump} us jump was never followed");
        assert_eq!(c.resyncs(), before + 1);
        // Re-anchored onto the new clock, not slewed towards it.
        let err = c.snapshot().at(local) as i64 - (sim.at(local) as i64 + jump);
        assert!(err.abs() < 1_000, "re-anchored {err} us off the new clock");
    }
}

/// The failure this rule replaced. At a thousand observations a second, a stall of a
/// few hundred milliseconds delays several hundred consecutive messages — so a rule
/// counting consecutive late *observations* fires three milliseconds into a
/// transient. The duration has to decide, not the count.
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn a_burst_of_delayed_messages_is_not_a_restart() {
    let sim = companion();
    let mut c = ClockSync::new(Config::COMPANION);
    // A thousand observations a second, as the command stream actually delivers.
    for step in 0..40_000u64 {
        sim.deliver(&mut c, step * 1_000, 320);
    }
    let before = c.resyncs();
    // The executor stalls for 300 ms: everything queued arrives at once, each message
    // reading as late as the stall was long.
    let stall_begin = 40_000_000u64;
    for step in 0..300u64 {
        c.observe(sim.at(stall_begin + step * 1_000), stall_begin + 300_000);
    }
    assert_eq!(
        c.resyncs(),
        before,
        "a 300 ms stall was mistaken for a clock restart"
    );
    // And the estimate itself is untouched by any of it.
    for step in 300..1_300u64 {
        sim.deliver(&mut c, stall_begin + step * 1_000, 320);
    }
    let at = stall_begin + 1_300_000;
    assert!(
        sim.error_us(&c, at).abs() <= TARGET_ACCURACY_US,
        "the stall moved the estimate by {} us",
        sim.error_us(&c, at)
    );
}

/// An implausible reading is refused outright rather than folded in. A timestamp
/// from a clock that is not the one being tracked — a beat from another vehicle on a
/// shared broker — would otherwise become the maximum the whole window rests on.
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn a_reading_from_another_clock_is_refused() {
    let sim = companion();
    let mut c = ClockSync::new(Config::COMPANION);
    for step in 0..2_000u64 {
        sim.deliver(&mut c, step * 10_000, 320);
    }
    let at = 20_000_000;
    let before = c.snapshot().at(at);
    // One beat from a node on another vehicle, whose clock counts from its own
    // boot and is nowhere near ours.
    c.observe(sim.at(at) + 900_000_000, at);
    assert_eq!(c.snapshot().at(at), before, "a foreign clock moved the map");
    assert!(c.rejected() > 0);
}

/// Published time never goes backwards. The bound that makes this true is on the
/// backward correction, so the test walks the fastest stream the node publishes
/// (the inertial one, ~625 us per sample) across a correction being applied.
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn published_time_never_goes_backwards() {
    let sim = Companion {
        offset_us: 5_400_000_000,
        // Negative: the companion runs slow, so every correction is a backward one.
        rate_ppm: -40,
    };
    let mut c = ClockSync::new(Config::COMPANION);
    let mut last = 0u64;
    let mut sample = 0u64;
    for step in 0..4_000u64 {
        sim.deliver(&mut c, step * 100_000, delay_us(step));
        let snap = c.snapshot();
        // Every inertial sample in the interval, mapped through the map in force.
        while sample < (step + 1) * 100_000 {
            let mapped = snap.at(sample);
            assert!(
                mapped > last,
                "sample at {sample} us mapped to {mapped}, not past {last}"
            );
            last = mapped;
            sample += 625;
        }
    }
}

/// A backward correction is bounded however large the residual, so a bad estimate
/// cannot drag the published stream back over a sample interval.
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn a_backward_correction_is_bounded() {
    let sim = companion();
    let mut c = ClockSync::new(Config::COMPANION);
    for step in 0..200u64 {
        sim.deliver(&mut c, step * 100_000, 320);
    }
    let local = 20_100_000;
    let before = c.snapshot().at(local) as i64;
    // Just inside the plausibility envelope, so it is tracked rather than refused.
    let behind = Config::COMPANION.with_floor_us - 1_000;
    c.observe((sim.at(local) as i64 - behind) as u64, local);
    let after = c.snapshot().at(local) as i64;
    assert!(
        before - after <= MAX_SLEW_BACK_US,
        "moved back {} us in one correction",
        before - after
    );
}

/// Re-acquisition discards the window, which described a clock that no longer
/// exists — but keeps the rate, which described the crystals, and afterwards they are
/// the same two crystals. Throwing it away would leave the map running flat for as
/// long as the window takes to refill, blind to a drift already measured.
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn a_resync_keeps_the_rate_and_drops_the_window() {
    let sim = companion();
    let mut c = ClockSync::new(Config::COMPANION);
    for step in 0..400u64 {
        sim.deliver(&mut c, step * 100_000, 320);
    }
    let rate = c.rate_ppb();
    assert!(
        rate != 0,
        "the rate never converged, so this proves nothing"
    );
    let mut local = 40_100_000;
    for _ in 0..60 {
        if c.observe(sim.at(local) + 60_000_000, local) == Event::Resynced {
            break;
        }
        local += 100_000;
    }
    assert_eq!(c.resyncs(), 1);
    assert_eq!(c.rate_ppb(), rate, "the crystals did not change");
    assert_eq!(c.residual_us(), 0);
}

/// Health is the alignment's, not the link's: an estimator with no companion time
/// behind it is unhealthy rather than trivially fine.
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn health_reports_the_alignment() {
    let sim = companion();
    let mut c = ClockSync::new(Config::COMPANION);
    assert!(!c.healthy());
    for step in 0..300u64 {
        sim.deliver(&mut c, step * 100_000, delay_us(step));
    }
    assert!(c.healthy());
    assert!(c.observations() >= 300);
}

/// The map extrapolates backwards for a sample older than the anchor, which is
/// every sample drained from a FIFO.
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn the_map_extrapolates_behind_the_anchor() {
    let snap = Snapshot {
        synced: true,
        anchor_local_us: 1_000_000,
        anchor_companion_us: 5_000_000,
        rate_ppb: 0,
    };
    assert_eq!(snap.at(1_000_000), 5_000_000);
    assert_eq!(snap.at(950_000), 4_950_000);
    assert_eq!(snap.offset_us(950_000), 4_000_000);
}

/// A sensor timing its own samples: a free-running timeline advanced by the part's
/// ticks, carried onto the firmware clock by the map under test.
///
/// The mirror of [`Companion`]. There the reading is taken before the instant it is
/// paired with, so it understates; here the firmware clock is read after the sample
/// has been drained, so it overstates. Latency is therefore always positive, and the
/// truth is the window's minimum rather than its maximum.
struct SensorClock {
    /// How much faster the sensor counts than real time, in parts per million.
    rate_ppm: i64,
    /// Firmware time.
    now_us: u64,
    /// Real time in which the sensor produced nothing. Its ticks do not count it.
    lost_us: u64,
}

impl SensorClock {
    fn new(rate_ppm: i64) -> Self {
        Self {
            rate_ppm,
            now_us: 0,
            lost_us: 0,
        }
    }

    /// The part's own timeline: never corrected, only advanced.
    fn timeline_us(&self) -> u64 {
        let counted = (self.now_us - self.lost_us) as i64;
        (counted + counted * self.rate_ppm / 1_000_000).max(0) as u64
    }

    /// The timestamp the firmware publishes for a sample taken now.
    fn stamp_us(&self, c: &ClockSync) -> u64 {
        c.snapshot().at(self.timeline_us())
    }

    /// One acquisition go-around: advance real time by `period_us`, then observe with
    /// the firmware clock read after a drain costing `latency_us`.
    fn drain(&mut self, c: &mut ClockSync, period_us: u64, latency_us: u64) {
        self.now_us += period_us;
        c.observe(self.now_us + latency_us, self.timeline_us());
    }

    /// Real time in which the part produced no samples at all. Its own ticks do not
    /// count it, so the timeline falls behind by the whole of it.
    fn lose(&mut self, us: u64) {
        self.now_us += us;
        self.lost_us += us;
    }

    /// How far the published timestamp trails real time. Positive is behind.
    fn lag_us(&self, c: &ClockSync) -> i64 {
        self.now_us as i64 - self.stamp_us(c) as i64
    }
}

/// A part that stops and restarts leaves its timeline behind the clock it is measured
/// against, so meeting it moves the output *forward* — and the map steps, because the
/// bound on correction exists to keep the output from going back, not to keep it from
/// catching up. This is the discontinuity SPH-LIB-DEV-009 is for, in the direction it can
/// serve even where the output must not decrease.
///
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn a_forward_discontinuity_still_resyncs_a_monotonic_map() {
    let mut c = ClockSync::new(Config::INERTIAL);
    let mut osc = SensorClock::new(0);
    for i in 0..48_000u64 {
        osc.drain(&mut c, 625, 40 + i % 30);
    }
    assert_eq!(c.resyncs(), 0, "resynced before anything happened");

    // The part produces nothing for three seconds: its timeline keeps the time it
    // counted, the firmware clock keeps all of it.
    osc.lose(3_000_000);
    for i in 0..48_000u64 {
        osc.drain(&mut c, 625, 40 + i % 30);
    }

    assert!(c.resyncs() >= 1, "never resynced onto the discontinuity");
    assert!(
        osc.lag_us(&c).abs() < 5_000,
        "map did not recover: {} us out",
        osc.lag_us(&c)
    );
}

/// A fast oscillator is corrected, not merely reported. This is the case an
/// offset-only discipline cannot touch: holding it needs the timeline pulled back,
/// and pulling a value back publishes a timestamp older than the one before it. The
/// correction lives in the map's rate instead, where going slower is not going
/// backwards.
///
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn a_fast_oscillator_is_corrected_and_not_only_reported() {
    let mut c = ClockSync::new(Config::INERTIAL);
    // 4400 ppm fast: a MEMS oscillator, the order this part actually shows.
    let mut osc = SensorClock::new(4_400);
    for i in 0..96_000u64 {
        osc.drain(&mut c, 625, 40 + i % 30);
    }
    // Undisciplined this is 60 s * 4400 ppm = 264 ms into the future and climbing.
    assert!(
        osc.lag_us(&c).abs() < 5_000,
        "published stamp {} us from the firmware clock",
        osc.lag_us(&c)
    );
    // And the rate is recovered, which is the number the console reports.
    let ppm = i64::from(c.rate_ppb()) / 1_000;
    assert!((-4_800..=-4_000).contains(&ppm), "measured {ppm} ppm");
}

/// A slow oscillator is held too — the direction the old forward-only step could
/// already manage, kept so the change is not a trade of one direction for the other.
///
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn a_slow_oscillator_is_corrected() {
    let mut c = ClockSync::new(Config::INERTIAL);
    let mut osc = SensorClock::new(-3_000);
    for i in 0..96_000u64 {
        osc.drain(&mut c, 625, 40 + i % 30);
    }
    assert!(
        osc.lag_us(&c).abs() < 5_000,
        "published stamp {} us from the firmware clock",
        osc.lag_us(&c)
    );
}

/// The published stream never goes backwards, through the corrections and whatever
/// the drain latency does. This is what forward-only bought outright and bounded
/// slew has to buy instead: a backward correction is capped well inside the
/// inter-sample interval, so the sample's own advance always outruns it.
///
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn the_published_timeline_never_moves_backwards() {
    let mut c = ClockSync::new(Config::INERTIAL);
    // Slow first, so the map settles on adding time, then abruptly fast — which is
    // the map having to take back everything it was adding. A steady rate never
    // demands a large backward correction, so it never exercises the bound that
    // ordering rests on; the reversal does.
    let mut osc = SensorClock::new(-3_000);
    let mut last = 0;
    for i in 0..160_000u64 {
        if i == 80_000 {
            osc.rate_ppm = 8_000;
        }
        osc.drain(&mut c, 625, 40 + (i * 7919) % 900);
        let stamp = osc.stamp_us(&c);
        assert!(
            stamp >= last,
            "published timestamp went backwards at {i}: {stamp} after {last}"
        );
        last = stamp;
    }
}

/// A stalled drain is the failure mode the direction exists to reject. It makes one
/// reading look far behind; a maximum filter would take it as the truth and ratchet
/// the map onto it. The window's minimum discards it for free.
///
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn a_stalled_drain_does_not_move_the_map() {
    let mut c = ClockSync::new(Config::INERTIAL);
    // A part running at exactly real time, so any movement is the filter's.
    let mut osc = SensorClock::new(0);
    for i in 0..96_000u64 {
        // Once a second, the executor is late by 5 ms.
        let latency = if i % 1_600 == 0 { 5_000 } else { 40 };
        osc.drain(&mut c, 625, latency);
    }
    assert!(
        osc.lag_us(&c).abs() < 500,
        "map moved {} us on a stall",
        osc.lag_us(&c)
    );
    let ppm = i64::from(c.rate_ppb()) / 1_000;
    assert!(ppm.abs() < 200, "fitted {ppm} ppm from a matched clock");
}

/// A converged map stops moving. The error a window reports never reaches zero — its
/// floor is the shortest drain that window happened to see — so a map that answered
/// every window would walk the timeline out at that floor for as long as the board is
/// up, which is the same unbounded drift the discipline exists to remove, arriving by
/// the discipline's own hand.
///
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn a_matched_oscillator_settles_and_stays_settled() {
    let mut c = ClockSync::new(Config::INERTIAL);
    // A part running at exactly real time behind a constant drain, so anything that
    // moves after convergence is the filter answering its own measurement floor.
    let mut osc = SensorClock::new(0);
    for _ in 0..48_000u64 {
        osc.drain(&mut c, 625, 60);
    }
    let settled = osc.lag_us(&c);

    for _ in 0..96_000u64 {
        osc.drain(&mut c, 625, 60);
    }
    // Settled means settled: a matched clock behind a constant drain moves the map
    // not at all, so the bound is a little headroom over zero rather than a
    // tolerance. A walk of even a few microseconds a minute is the failure.
    let walked = osc.lag_us(&c) - settled;
    assert!(
        walked.abs() < 10,
        "walked {walked} us in the sixty seconds after settling"
    );
    assert_eq!(c.resyncs(), 0, "resynced on a clock that never moved");
}

/// Fitting a new rate when a bucket closes must re-anchor at `local_us` before
/// changing `rate_ppb`, so the backward move at `local_us` never exceeds
/// `MAX_SLEW_BACK_US` in COMPANION mode (SPH-LIB-DEV-009).
///
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn rate_fit_does_not_exceed_max_slew_back_in_companion_mode() {
    let sim = Companion {
        offset_us: 5_400_000_000,
        rate_ppm: -150,
    };
    let mut c = ClockSync::new(Config::COMPANION);
    for step in 0..12u64 {
        let send = step * 1_000_000;
        let local = send + 320;
        let before = c.snapshot().at(local) as i64;
        let event = c.observe(sim.at(send), local);
        if event == Event::Tracking {
            let after = c.snapshot().at(local) as i64;
            let back = before - after;
            assert!(
                back <= MAX_SLEW_BACK_US,
                "step {step}: companion mode jumped back {back} us (limit {MAX_SLEW_BACK_US} us)"
            );
        }
    }
    assert_ne!(
        c.rate_ppb(),
        0,
        "no rate fit ran; the test did not exercise SPH-LIB-DEV-009"
    );
}

/// Fitting a new rate when a bucket closes must re-anchor at `local_us` before
/// changing `rate_ppb`, so the backward move at `local_us` never exceeds
/// `MAX_SLEW_BACK_US` in INERTIAL mode (SPH-LIB-DEV-009).
///
/// @relation(SPH-LIB-DEV-009, scope=function, role=Verifies)
#[test]
fn rate_fit_does_not_exceed_max_slew_back_in_inertial_mode() {
    let mut c = ClockSync::new(Config::INERTIAL);
    let mut osc = SensorClock::new(5_000);
    for step in 0..12u64 {
        osc.now_us += 1_000_000;
        let local = osc.timeline_us();
        let before = c.snapshot().at(local) as i64;
        let event = c.observe(osc.now_us + 40, local);
        if event == Event::Tracking {
            let after = c.snapshot().at(local) as i64;
            let back = before - after;
            assert!(
                back <= MAX_SLEW_BACK_US,
                "step {step}: inertial mode jumped back {back} us (limit {MAX_SLEW_BACK_US} us)"
            );
        }
    }
    assert_ne!(
        c.rate_ppb(),
        0,
        "no rate fit ran; the test did not exercise SPH-LIB-DEV-009"
    );
}
