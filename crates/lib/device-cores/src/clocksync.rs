// @relation(SPH-LIB-DEV-009, SPH-LIB-DEV-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Portable clock-alignment core: what the companion's clock reads, expressed in
//! the local clock.
//!
//! Pure, runtime-agnostic logic (SPH-LIB-DEV-001) shared by the firmware's NATS path and
//! host tests. The glue owns the subscription, the decoders and the monotonic
//! clock; this owns the estimate. Two free-running oscillators is the whole
//! problem: the node counts from its own reset and the companion from its own
//! boot, so the two agree only by accident, and they drift apart at the difference
//! of their crystals for as long as they run.
//!
//! The estimate is an affine map from local time to companion time — an offset
//! and a rate. Both are needed. A relative rate error of a few tens of parts per
//! million is ordinary for two crystals, and at 30 ppm an offset-only estimate
//! walks past five milliseconds every hundred seconds, so an offset-only tracker
//! spends its life stepping. Estimating the rate moves the correction from the
//! value to its derivative, where it belongs, and the offset then only has to
//! absorb what the rate estimate misses.
//!
//! One observation is a companion timestamp and the local time it arrived at, so
//! `raw = companion - local` is the true offset less the transport delay. The
//! delay is unknown but never negative, which makes the arithmetic one-sided: the
//! *largest* raw value in a window is the least-delayed one and therefore the best
//! estimate, a late packet can only pull an observation down, and a raw value
//! *above* the model cannot be explained by delay at all. That last asymmetry is
//! what separates a reboot from a stalled packet without a timer.
//!
//! What remains is a bias, not an error: every estimate is early by the minimum
//! one-way delay, which is the same for every message and small against the five
//! milliseconds this has to hold.
//!

/// Accuracy the alignment is required to hold against the companion's base
/// (SPH-LIB-DEV-009). Not a correction trigger — it is the threshold at which the node
/// reports its own alignment unhealthy.
pub const TARGET_ACCURACY_US: i64 = 5_000;

/// Which end of a window carries the truth: the extreme the measurement error
/// cannot reach.
///
/// Both cases here are one-sided, and in opposite directions. The direction is what
/// decides which reading a window rests on, which readings are implausible enough to
/// reject, and which end a bucket has to be near to inform the rate — so it is part
/// of the tuning and not a property of the machinery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extreme {
    /// The error understates the reading, so the largest is the least disturbed. A
    /// companion across a link: transit only ever adds to the local time it is paired
    /// with, never subtracts.
    Max,
    /// The error overstates it, so the smallest is. A sensor whose sample is
    /// timestamped by a clock read after the sample was drained: the drain only ever
    /// adds to the error, never subtracts.
    Min,
}

/// What the estimator is being pointed at.
///
/// The machinery is the same for any two free-running clocks; the numbers are not.
/// Held together as one named block so the tuning is read and changed in one place
/// rather than scattered across the file as bare constants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// Largest relative rate this pair of clocks could credibly show (ppm). A fit
    /// beyond it is noise or a bad window.
    pub max_rate_ppm: i64,
    /// Fastest the true offset can move (ppm) — the bound on what is explicable as
    /// drift rather than as a fault. An order of magnitude above the expected rate,
    /// so nothing ordinary reaches it.
    pub max_drift_ppm: i64,
    /// Allowance in the direction the error cannot reach (us): tight, because a
    /// reading there is a clock that is not the one being tracked, and it would
    /// become the extreme the whole window rests on.
    pub against_floor_us: i64,
    /// Allowance in the direction the error can reach (us): generous, because a
    /// reading there is the ordinary case and is never the extreme.
    pub with_floor_us: i64,
    /// Ceiling on how fast the offset is corrected (ppm).
    ///
    /// Has to exceed `max_rate_ppm`, and by a margin: until the window is long
    /// enough to fit a rate the model runs flat, so the offset walks away at the
    /// full relative rate and the slew is what has to bring it back. A ceiling below
    /// the rate it is chasing never catches up at all.
    pub max_slew_ppm: i64,
    /// The end of a window the measurement error cannot reach.
    pub truth: Extreme,
    /// Whether the mapped output has to be non-decreasing.
    ///
    /// Separate from `truth`, which is about where the measurement error can push a
    /// reading; this is about what the consumer can take. A timestamp on a message
    /// may jump: stamped late beats stamped wrong. A timestamp a consumer subtracts
    /// from the one before it to get an interval may not, because a step back there
    /// is not a late reading but a negative interval.
    pub monotonic_output: bool,
}

impl Config {
    /// A companion across the network. Two crystals of the same class differ by tens
    /// of parts per million; the transport is a local link whose floor is a few
    /// hundred microseconds and whose queues are milliseconds.
    pub const COMPANION: Config = Config {
        max_rate_ppm: 200,
        max_drift_ppm: 500,
        against_floor_us: 20_000,
        with_floor_us: 500_000,
        max_slew_ppm: 200,
        truth: Extreme::Max,
        monotonic_output: false,
    };

    /// The inertial part's own oscillator against the firmware clock. Not two
    /// crystals: the sensor times its samples from an internal oscillator whose error
    /// is measured in thousands of parts per million rather than tens, so every bound
    /// here is two orders larger than the companion's. The measurement is the mirror
    /// of that link's — the firmware clock is read after the sample was drained, so
    /// the error overstates and the window's minimum is the truth.
    ///
    /// `max_slew_ppm` clears `max_rate_ppm` by half again: until the window is long
    /// enough to fit a rate the model runs flat and the offset walks away at the full
    /// oscillator error, and a slew below that never catches up.
    pub const INERTIAL: Config = Config {
        max_rate_ppm: 20_000,
        max_drift_ppm: 50_000,
        against_floor_us: 50,
        with_floor_us: 20_000,
        max_slew_ppm: 30_000,
        truth: Extreme::Min,
        monotonic_output: true,
    };
}

/// How long the world has to stay changed before the map moves to meet it (SPH-LIB-DEV-009).
///
/// Duration, not a count of observations. Observations are not independent evidence:
/// whatever delays one message delays the burst around it, so a stall of a few
/// milliseconds produces as many consecutive implausible readings as the link has
/// messages in it — thousands per second on this path. Counting those counts the
/// message rate, not the fault. Two seconds of nothing plausible is two seconds at
/// any message rate at all, and no transient on this link lasts it.
pub const RESYNC_CONFIRM_US: u64 = 2_000_000;

/// Ceiling on a single backward correction, whatever the elapsed time (SPH-LIB-DEV-009).
///
/// This is what makes the mapped stream monotonic rather than nearly so. Two
/// consecutive samples stay strictly ordered as long as they are further apart than
/// this; the closest spaced anywhere on this node are the inertial samples at
/// about 625 us, which clears it six times over.
pub const MAX_SLEW_BACK_US: i64 = 100;

/// Longest interval the slew budget accrues over (us). Bounds the largest single
/// correction to five seconds' worth of slew, so an estimator that has sat at zero
/// residual has not banked one large move to spend at once.
pub const MAX_SLEW_ACCRUAL_US: i64 = 5_000_000;

/// Window a single observation bucket spans (us). One second: long enough that the
/// maximum over the bucket has seen the quiet moments between whatever else is on
/// the link, short enough that the history still spans the fit window.
const BUCKET_US: u64 = 1_000_000;

/// Buckets retained. Thirty-two seconds of history — the fit averages the
/// per-bucket noise down by a factor of about six, which is what puts the rate
/// estimate inside a few parts per million.
const BUCKETS: usize = 32;

/// Buckets required before a rate is fitted at all. Below this the window is too
/// short to separate rate from noise, and the offset is tracked alone.
const MIN_FIT_BUCKETS: usize = 8;

/// How far below the window's best a bucket may sit and still inform the rate (us).
///
/// A bucket's value is its least-delayed observation, so a bucket sitting well below
/// the rest is one whose quiet moment never came. Its delay is unknown and unrelated
/// to the clocks, so it carries noise where the fit needs a line, and averaging it in
/// is what a least-squares fit does unless it is told not to. Wide enough to keep
/// every bucket on a link whose floor is the usual few hundred microseconds.
const FIT_BAND_US: i64 = 2_000;

/// Where the alignment stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// No companion timestamp has been seen. Local time is all there is, and it
    /// is not the companion's (SPH-LIB-DEV-009).
    Unsynced,
    /// Aligned and tracking.
    Synced,
}

/// What an observation did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Folded into the estimate; nothing worth reporting.
    Tracking,
    /// The first companion timestamp: the map exists from here.
    Acquired,
    /// A discontinuity was confirmed and the map re-anchored across it.
    Resynced,
}

/// The affine map, as much of the estimator's state as a publisher needs.
///
/// Taken once per publish round and applied to every timestamp in it. The
/// alternative — asking the estimator per message — would take a lock several
/// thousand times a second to read a value that changes at most once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// Whether the map means anything yet.
    pub synced: bool,
    /// Local time the map is anchored at.
    pub anchor_local_us: u64,
    /// Companion time at that anchor.
    pub anchor_companion_us: u64,
    /// Companion time per local time, as a deviation from unity in parts per
    /// billion.
    pub rate_ppb: i32,
}

impl Snapshot {
    /// The map with no companion time behind it: local time, unchanged.
    pub const UNSYNCED: Snapshot = Snapshot {
        synced: false,
        anchor_local_us: 0,
        anchor_companion_us: 0,
        rate_ppb: 0,
    };

    /// Companion time for a local timestamp, or the timestamp unchanged while
    /// there is no map.
    ///
    /// Accepts a timestamp from before the anchor — a sample drained from a FIFO
    /// is older than the moment it is published — and extrapolates backwards
    /// through the same rate.
    #[must_use]
    pub fn at(&self, local_us: u64) -> u64 {
        if !self.synced {
            return local_us;
        }
        let elapsed = (local_us as i64).saturating_sub(self.anchor_local_us as i64);
        // The rate correction over the elapsed interval. Both terms stay far inside
        // i64 because the anchor is moved to the present at every observation, so
        // `elapsed` is an inter-observation gap rather than an uptime.
        let scaled =
            elapsed.saturating_add(elapsed.saturating_mul(self.rate_ppb as i64) / 1_000_000_000);
        (self.anchor_companion_us as i64)
            .saturating_add(scaled)
            .max(0) as u64
    }

    /// The map's current offset: companion time less local time, at `local_us`.
    #[must_use]
    pub fn offset_us(&self, local_us: u64) -> i64 {
        (self.at(local_us) as i64).saturating_sub(local_us as i64)
    }
}

/// One retained bucket: the largest raw offset seen in it, and when.
#[derive(Clone, Copy, Debug, Default)]
struct Bucket {
    local_us: u64,
    raw_us: i64,
}

/// Offset-and-rate estimator over companion timestamps.
#[derive(Clone, Copy, Debug)]
pub struct ClockSync {
    cfg: Config,
    state: State,
    anchor_local_us: u64,
    anchor_companion_us: u64,
    rate_ppb: i32,
    /// End of the bucket currently accumulating.
    bucket_end_us: u64,
    /// Best (largest) raw offset in the current bucket, and when it was seen.
    bucket: Bucket,
    bucket_open: bool,
    /// Closed buckets, oldest first once full.
    history: [Bucket; BUCKETS],
    history_len: usize,
    history_head: usize,
    /// Local time the offset was last corrected, which bounds the next correction.
    last_slew_us: u64,
    /// When the current unbroken run of implausible observations began, and the best
    /// of them — what the map would move to if the run outlasts its confirmation.
    excursion_since_us: Option<u64>,
    excursion_best: Bucket,
    /// Observations refused as implausible since reset.
    rejected: u32,
    /// Observations folded in since reset.
    observations: u32,
    /// Discontinuities crossed since reset.
    resyncs: u32,
    /// Distance between the fitted offset and the map at the last fit.
    residual_us: i64,
}

impl ClockSync {
    /// A fresh estimator with nothing behind it, pointed at the pair of clocks
    /// `cfg` describes.
    #[must_use]
    pub const fn new(cfg: Config) -> Self {
        Self {
            cfg,
            state: State::Unsynced,
            anchor_local_us: 0,
            anchor_companion_us: 0,
            rate_ppb: 0,
            bucket_end_us: 0,
            bucket: Bucket {
                local_us: 0,
                raw_us: 0,
            },
            bucket_open: false,
            history: [Bucket {
                local_us: 0,
                raw_us: 0,
            }; BUCKETS],
            history_len: 0,
            history_head: 0,
            last_slew_us: 0,
            excursion_since_us: None,
            excursion_best: Bucket {
                local_us: 0,
                raw_us: 0,
            },
            rejected: 0,
            observations: 0,
            resyncs: 0,
            residual_us: 0,
        }
    }

    /// The map, for a publisher to apply.
    #[must_use]
    pub const fn snapshot(&self) -> Snapshot {
        Snapshot {
            synced: matches!(self.state, State::Synced),
            anchor_local_us: self.anchor_local_us,
            anchor_companion_us: self.anchor_companion_us,
            rate_ppb: self.rate_ppb,
        }
    }

    /// Whether the estimator has a map: unsynced before the first companion timestamp,
    /// synced after it.
    #[must_use]
    pub const fn state(&self) -> State {
        self.state
    }

    /// Whether the alignment currently holds [`TARGET_ACCURACY_US`] (SPH-LIB-DEV-009). An
    /// unsynced estimator is not healthy: it has no alignment to hold.
    #[must_use]
    pub const fn healthy(&self) -> bool {
        matches!(self.state, State::Synced) && self.residual_us.abs() <= TARGET_ACCURACY_US
    }

    /// Distance between the fitted offset and the applied map at the last fit — how
    /// much correction is still outstanding.
    #[must_use]
    pub const fn residual_us(&self) -> i64 {
        self.residual_us
    }

    /// Observations folded in since reset, the accepted and the refused.
    #[must_use]
    pub const fn observations(&self) -> u32 {
        self.observations
    }

    /// Discontinuities crossed since reset: each time the map stepped onto a confirmed
    /// excursion.
    #[must_use]
    pub const fn resyncs(&self) -> u32 {
        self.resyncs
    }

    /// Observations refused as implausible — delayed, or from a clock that is not
    /// the one being tracked. A steady trickle is an ordinary link; a burst that
    /// stops is a stall somewhere, and this is the only place it is visible.
    #[must_use]
    pub const fn rejected(&self) -> u32 {
        self.rejected
    }

    /// The map's offset at `local_us`, for reporting.
    #[must_use]
    pub fn offset_us(&self, local_us: u64) -> i64 {
        self.snapshot().offset_us(local_us)
    }

    /// Companion time per local time, as a deviation from unity in parts per
    /// billion.
    #[must_use]
    pub const fn rate_ppb(&self) -> i32 {
        self.rate_ppb
    }

    /// Fold in one companion timestamp and the local time it arrived at.
    ///
    /// `companion_us` must be a timestamp the companion wrote from its own clock as
    /// it sent the message. A timestamp relayed from somewhere else — including one
    /// this node produced and something echoed back — is not an observation of
    /// the companion's clock and would pull the estimate towards agreeing with
    /// itself. Selecting the right messages is the caller's job (SPH-LIB-DEV-009).
    ///
    /// @relation(SPH-LIB-DEV-009, scope=function)
    pub fn observe(&mut self, companion_us: u64, local_us: u64) -> Event {
        self.observations = self.observations.saturating_add(1);
        let raw = (companion_us as i64).saturating_sub(local_us as i64);

        if matches!(self.state, State::Unsynced) {
            self.acquire(raw, local_us);
            return Event::Acquired;
        }

        // Is this reading something the two clocks could have done? The offset moves
        // at the difference between two crystals and no faster, so the model plus a
        // drift allowance is the whole of what is possible. Anything outside that did
        // not come from the clocks (SPH-LIB-DEV-009).
        let deviation = raw.saturating_sub(self.snapshot().offset_us(local_us));
        let (ahead, behind) = self.envelope(local_us);
        if deviation > ahead || deviation < -behind {
            self.rejected = self.rejected.saturating_add(1);
            return self.excursion(raw, local_us);
        }

        // Plausible: the world is as the map says, so whatever run of implausible
        // readings preceded this was a disturbance and is over.
        self.excursion_since_us = None;
        let next_rate =
            if self.accumulate(raw, local_us).is_some() && self.history_len >= MIN_FIT_BUCKETS {
                // A closed bucket is the only thing that changes the slope, so the fit
                // runs once a bucket rather than once an observation — a thousand times
                // less often on the busiest path, for an answer that cannot have moved.
                self.fit_rate(local_us)
            } else {
                self.rate_ppb
            };
        self.retarget(local_us, next_rate);
        Event::Tracking
    }

    /// How far from the model a reading may fall and still be the clocks (SPH-LIB-DEV-009),
    /// as an allowance ahead and an allowance behind.
    ///
    /// Two figures rather than one because the two directions fail differently: only
    /// a reading ahead of the model can corrupt the estimate, and only a reading
    /// behind it can be explained by the transport. The drift term is common to both
    /// — it is how far the offset could genuinely have moved since the map was last
    /// anchored, which matters when readings are seconds apart rather than
    /// milliseconds.
    fn envelope(&self, local_us: u64) -> (i64, i64) {
        let since = (local_us as i64)
            .saturating_sub(self.anchor_local_us as i64)
            .max(0);
        // The elapsed term is capped at one bucket, and the cap is the point. The
        // anchor moves on every accepted reading, so this is normally a few
        // milliseconds. It only grows when nothing is being accepted — which is
        // precisely the case where the model is wrong and the readings refusing to
        // fit it are the truth. Uncapped, the envelope widens until the wrong model
        // swallows them again, the excursion resets just short of confirming, and
        // the escape hatch that exists for exactly this can never fire. Past one
        // bucket without an accepted reading the model is not stale, it is wrong.
        let since = since.min(BUCKET_US as i64);
        let drift = since.saturating_mul(self.cfg.max_drift_ppm) / 1_000_000;
        // The tight allowance goes on the side the error cannot reach: a reading
        // there is not the clock being tracked, and admitting one would make it the
        // extreme the whole window rests on. The generous one goes where the error
        // does reach, which is the ordinary case and never the extreme.
        let against = self.cfg.against_floor_us.saturating_add(drift);
        let with = self.cfg.with_floor_us.saturating_add(drift);
        match self.cfg.truth {
            Extreme::Max => (against, with),
            Extreme::Min => (with, against),
        }
    }

    /// Fold one implausible reading into the current excursion, and move the map to
    /// meet it once the excursion has lasted long enough to be the world rather than
    /// a disturbance (SPH-LIB-DEV-009).
    ///
    /// Nothing here reaches the estimate. A reading this core cannot explain is not
    /// evidence about the offset, and admitting one to the bucket would let a single
    /// stalled — or foreign — timestamp become the maximum the whole window is built
    /// on.
    fn excursion(&mut self, raw: i64, local_us: u64) -> Event {
        let began = match self.excursion_since_us {
            None => {
                self.excursion_since_us = Some(local_us);
                self.excursion_best = Bucket {
                    local_us,
                    raw_us: raw,
                };
                return Event::Tracking;
            }
            Some(began) => began,
        };
        if self.better(raw, self.excursion_best.raw_us) {
            self.excursion_best = Bucket {
                local_us,
                raw_us: raw,
            };
        }
        if local_us.saturating_sub(began) < RESYNC_CONFIRM_US {
            return Event::Tracking;
        }
        self.confirm_excursion(local_us)
    }

    /// Move the map onto an excursion that has lasted long enough to be the world: a step
    /// to the best reading of the excursion, or a walk towards it under the slew bound when
    /// the step would move a monotonic output back (SPH-LIB-DEV-009).
    fn confirm_excursion(&mut self, local_us: u64) -> Event {
        let onto = self.excursion_best;
        let target = self.project(onto, local_us, self.rate_ppb);
        let goes_back =
            (local_us as i64).saturating_add(target) < self.snapshot().at(local_us) as i64;
        // A map whose output cannot decrease cannot take the step, so it
        // walks instead: the excursion stays open and every observation
        // moves the offset towards it under the slew bound, until the
        // readings fit the model again and ordinary tracking resumes.
        //
        // Only this direction. A restart — the discontinuity this exists
        // for — moves a timeline back to zero while the clock it is
        // measured against runs on, so the offset jumps *up* and the
        // output jumps forward, which is allowed. An excursion needing
        // the output to go back is not a restart; it is a rate that has
        // changed, and the rate is fitted rather than stepped.
        if self.cfg.monotonic_output && goes_back {
            self.slew_towards(target, local_us);
            return Event::Tracking;
        }
        self.resync(onto);
        Event::Resynced
    }

    /// Anchor the map on the first observation. Nothing is known about the rate from
    /// one point, so the map starts flat and earns its slope from the window.
    fn acquire(&mut self, raw: i64, local_us: u64) {
        self.state = State::Synced;
        self.rate_ppb = 0;
        self.anchor_on(Bucket {
            local_us,
            raw_us: raw,
        });
        self.bucket_open = false;
        let _ = self.accumulate(raw, local_us);
    }

    /// Cross a discontinuity: the window describes a clock that no longer exists, so
    /// it goes with the anchor.
    ///
    /// The rate does not. A restart moves a clock's value, not the crystal driving
    /// it, so the ratio between the two oscillators is the one thing that survives —
    /// and discarding it would leave the map running flat for as long as the window
    /// takes to refill, blind to a drift it had already measured.
    ///
    /// Anchored on the bucket rather than on the observation that exposed the jump:
    /// a single reading is exactly what this core does not trust anywhere else, and
    /// anchoring on one is how a stalled message became a lasting offset error.
    fn resync(&mut self, closed: Bucket) {
        self.resyncs = self.resyncs.saturating_add(1);
        self.anchor_on(closed);
    }

    /// Put the map on `at`, and clear the evidence behind the old one.
    fn anchor_on(&mut self, at: Bucket) {
        self.residual_us = 0;
        self.excursion_since_us = None;
        self.history_len = 0;
        self.history_head = 0;
        self.bucket_open = false;
        self.last_slew_us = at.local_us;
        self.anchor_local_us = at.local_us;
        self.anchor_companion_us = (at.local_us as i64).saturating_add(at.raw_us).max(0) as u64;
    }

    /// Fold an observation into the current bucket, returning the bucket it closed
    /// if this observation started a new one.
    fn accumulate(&mut self, raw: i64, local_us: u64) -> Option<Bucket> {
        if !self.bucket_open {
            self.open_bucket(raw, local_us);
            return None;
        }
        if local_us >= self.bucket_end_us {
            let closed = self.bucket;
            self.push_history(closed);
            self.open_bucket(raw, local_us);
            return Some(closed);
        }
        // The extreme is the least-disturbed observation in the bucket (SPH-LIB-DEV-009):
        // whichever end the measurement error cannot reach.
        if self.better(raw, self.bucket.raw_us) {
            self.bucket = Bucket {
                local_us,
                raw_us: raw,
            };
        }
        None
    }

    fn open_bucket(&mut self, raw: i64, local_us: u64) {
        self.bucket = Bucket {
            local_us,
            raw_us: raw,
        };
        self.bucket_end_us = local_us.saturating_add(BUCKET_US);
        self.bucket_open = true;
    }

    fn push_history(&mut self, bucket: Bucket) {
        if self.history_len < BUCKETS {
            self.history[self.history_len] = bucket;
            self.history_len += 1;
            return;
        }
        self.history[self.history_head] = bucket;
        self.history_head = (self.history_head + 1) % BUCKETS;
    }

    /// The `i`-th retained bucket, oldest first.
    fn history_at(&self, i: usize) -> Bucket {
        if self.history_len < BUCKETS {
            return self.history[i.min(BUCKETS - 1)];
        }
        self.history[(self.history_head + i) % BUCKETS]
    }

    /// Re-fit the rate over the window, then move the map towards the fitted offset
    /// by as much as the slew allows.
    ///
    /// The anchor moves to `local_us` first. The map is anchor-relative, so changing
    /// the rate without re-anchoring would move every timestamp by the rate change
    /// times the age of the anchor — a step, produced by a correction meant to avoid
    /// one (SPH-LIB-DEV-009).
    fn retarget(&mut self, local_us: u64, next_rate: i32) {
        // The offset comes from the single best observation in the window carried
        // forward at the fitted rate — never from the fit's own level. A
        // least-squares level is an average, and the average of a one-sided error is
        // that error.
        let target_raw = self.best_offset(local_us, next_rate);
        self.slew_towards(target_raw, local_us);
        // Commit the new rate only after `slew_towards` moves the anchor to
        // `local_us` under the previous rate, so the rate change never applies
        // across the age of the old anchor (SPH-LIB-DEV-009).
        self.rate_ppb = next_rate;
    }

    /// Move the map towards an offset of `target_raw` at `local_us`, by no more than
    /// the slew allows, and re-anchor where it lands.
    fn slew_towards(&mut self, target_raw: i64, local_us: u64) {
        let m_now = self.snapshot().at(local_us);
        let target_now = (local_us as i64).saturating_add(target_raw);
        let residual = target_now.saturating_sub(m_now as i64);
        self.residual_us = residual;

        let step = self.bounded_correction(residual, local_us);
        // The budget accrues from the last correction actually made, not from the
        // last observation. Recomputing it per observation would floor it to nothing
        // whenever observations arrive faster than the slew earns a microsecond —
        // which the command stream does — and the offset would never close.
        if step != 0 {
            self.last_slew_us = local_us;
        }
        self.anchor_local_us = local_us;
        self.anchor_companion_us = (m_now as i64).saturating_add(step).max(0) as u64;
    }

    /// How much of `residual` may be applied now (SPH-LIB-DEV-009): a rate ceiling against
    /// elapsed time in both directions, and an absolute ceiling backwards, which is
    /// what keeps the published stream ordered.
    ///
    /// The elapsed time is itself capped, so an estimator that has sat at zero
    /// residual for a long time has not banked a large correction to spend in one
    /// go — the ceiling is a ceiling on the jump, not only on the average.
    fn bounded_correction(&self, residual: i64, local_us: u64) -> i64 {
        let elapsed = (local_us as i64)
            .saturating_sub(self.last_slew_us as i64)
            .clamp(0, MAX_SLEW_ACCRUAL_US);
        let allowance = elapsed.saturating_mul(self.cfg.max_slew_ppm) / 1_000_000;
        if residual >= 0 {
            residual.min(allowance)
        } else {
            residual.max(-allowance).max(-MAX_SLEW_BACK_US)
        }
    }

    /// Least squares over the retained buckets, for the rate alone.
    ///
    /// Only buckets within [`FIT_BAND_US`] of the window's best contribute: the rest
    /// never saw a quiet moment, and their level says more about the link than about
    /// either clock. If too few survive the band, the rate already believed is kept
    /// — a link too congested to measure a rate through is a reason to stop
    /// adjusting one, not to fit a line through its noise.
    ///
    /// Fitted in reduced coordinates — milliseconds and microseconds against the
    /// oldest bucket — so the magnitudes stay small however long either side has
    /// been up: the absolute offset can be hours, while its change across the window
    /// is microseconds. The sums are accumulated wide because a least-squares slope
    /// is quadratic in the window, and the headroom is not worth reasoning about
    /// twice.
    fn fit_rate(&self, local_us: u64) -> i32 {
        // Two passes, because the band and the slope each need the other. Judging a
        // bucket by how far it falls short means projecting it forward, and
        // projecting it forward means already knowing the rate — so at a rate the
        // current estimate is badly wrong about, every bucket looks like an outlier
        // and none is left to fit. The first pass admits everything and gets a slope
        // roughly right; the second uses it to say which buckets were worth having.
        let rough = self.fit_slope(local_us, None, self.rate_ppb);
        self.fit_slope(local_us, Some(FIT_BAND_US), rough)
    }

    /// One least-squares pass. `band` limits it to buckets within that shortfall of
    /// the window's best, projected at `at_rate`; `None` admits every bucket.
    fn fit_slope(&self, local_us: u64, band: Option<i64>, at_rate: i32) -> i32 {
        let best = self.best_offset(local_us, at_rate);
        let base = self.history_at(0);

        let (mut n, mut sum_t, mut sum_y, mut sum_tt, mut sum_ty) =
            (0i128, 0i128, 0i128, 0i128, 0i128);
        let mut i = 0;
        while i < self.history_len {
            let b = self.history_at(i);
            let outside_band = match band {
                Some(band) => self.shortfall(best, self.project(b, local_us, at_rate)) > band,
                None => false,
            };
            if outside_band {
                i += 1;
                continue;
            }
            let t = (b.local_us.saturating_sub(base.local_us) / 1_000) as i128;
            let y = b.raw_us.saturating_sub(base.raw_us) as i128;
            n += 1;
            sum_t += t;
            sum_y += y;
            sum_tt += t * t;
            sum_ty += t * y;
            i += 1;
        }
        if n < MIN_FIT_BUCKETS as i128 {
            return self.rate_ppb;
        }

        let den = n * sum_tt - sum_t * sum_t;
        // A window with no spread in time carries no rate information.
        if den == 0 {
            return self.rate_ppb;
        }
        // Slope in us per ms, which is a thousand parts per million.
        let slope_ppb = ((n * sum_ty - sum_t * sum_y) * 1_000_000) / den;
        let limit = (self.cfg.max_rate_ppm * 1_000) as i128;
        slope_ppb.clamp(-limit, limit) as i32
    }

    /// The best offset the window supports at `local_us`: every bucket carried
    /// forward at `rate_ppb` to a common instant, and the largest taken.
    ///
    /// The largest, because delay is one-sided — a bucket can only understate the
    /// offset, never overstate it — so the maximum is the observation that queued
    /// the least, wherever in the window it happened to land.
    fn best_offset(&self, local_us: u64, rate_ppb: i32) -> i64 {
        let mut best = None;
        if self.bucket_open {
            best = Some(self.project(self.bucket, local_us, rate_ppb));
        }
        let mut i = 0;
        while i < self.history_len {
            let p = self.project(self.history_at(i), local_us, rate_ppb);
            best = Some(match best {
                Some(b) if !self.better(p, b) => b,
                _ => p,
            });
            i += 1;
        }
        best.unwrap_or(self.bucket.raw_us)
    }

    /// Whether `a` is better evidence than `b`: further in the direction the
    /// measurement error cannot push it.
    fn better(&self, a: i64, b: i64) -> bool {
        match self.cfg.truth {
            Extreme::Max => a > b,
            Extreme::Min => a < b,
        }
    }

    /// How far `p` falls short of the window's best, in the direction the error can
    /// reach. Always non-negative.
    fn shortfall(&self, best: i64, p: i64) -> i64 {
        match self.cfg.truth {
            Extreme::Max => best.saturating_sub(p),
            Extreme::Min => p.saturating_sub(best),
        }
    }

    /// One bucket's offset carried to `local_us` at `rate_ppb`.
    fn project(&self, b: Bucket, local_us: u64, rate_ppb: i32) -> i64 {
        let elapsed = (local_us as i64).saturating_sub(b.local_us as i64);
        b.raw_us
            .saturating_add(elapsed.saturating_mul(rate_ppb as i64) / 1_000_000_000)
    }
}

// Bounded model-checking proofs (Kani, HA-PANIC-EVIDENCE). The estimator takes a timestamp
// off the network and turns it into arithmetic that every published timestamp then
// passes through, so a panic here is a watchdog reset caused by a remote value.
#[cfg(kani)]
mod proofs;

#[cfg(test)]
mod tests;
