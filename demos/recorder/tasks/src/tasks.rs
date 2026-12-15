// @relation(DEMO-REC-003, DEMO-HOST-005, DEMO-HOST-006, SPH-TGT-011, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The tasks of the recorder demonstration.
//!
//! The sensor publishes a fixed number of samples and then waits. The recorder writes each sample
//! that it reads as an MCAP message, and counts each sample that it did not read: a sample that the
//! sensor published before the recorder started, and a sample that the ring overwrote before the
//! recorder read it (DEMO-REC-003). It closes the recording when it reads the last sample.

use crate::declarations::{RecorderHandles, SensorHandles, SupervisorHandles, ids};
use crate::json::{ATTITUDE_SCHEMA, MAX_JSON, attitude};
use crate::types::Attitude;
use hs_sophron_block_device::BlockDevice;
use hs_sophron_cell::RingRead;
use hs_sophron_exfat::file::{File, OpenOptions};
use hs_sophron_exfat::file_system::FileSystem;
use hs_sophron_io::block::RemoteBlockDevice;
use hs_sophron_mcap::{Channel, MessageHeader, Writer};
use hs_sophron_supervisor::Policy;
use hs_sophron_task::{Start, Sys, Task, Timer};

/// The number of samples that the sensor publishes.
pub const SAMPLES: u32 = 200;
/// The sample period of the sensor: 100 Hz.
const SAMPLE_PERIOD_US: u64 = 10_000;
/// The period of the recorder: it drains the ring every 50 ms.
const DRAIN_PERIOD_US: u64 = 50_000;
/// The size of a sector of the volume.
const SECTOR: usize = 512;
/// The name of the recording file: the first session (DEMO-REC-004).
pub const RECORDING: &str = "00000001.mcap";
/// The channel and schema identifiers of the attitude stream.
const CHANNEL: u16 = 1;
const SCHEMA: u16 = 1;
/// The channel of the attitude stream: JSON messages on the topic of the estimate.
const ATTITUDE_CHANNEL: Channel<'static> = Channel {
    id: CHANNEL,
    schema_id: SCHEMA,
    topic: "/estimate/attitude",
    message_encoding: "json",
};
/// The size of the recording buffer, and the free space below which the recorder writes it out.
const BUFFER_BYTES: usize = 4_096;
const WRITE_OUT_BELOW: usize = 512;
/// The serial number and the label of a volume that the recorder formats.
const VOLUME_SERIAL: u32 = 0x0E5E_0050;
const VOLUME_LABEL: &str = "RECORDER";

/// The volume of the recorder, through the block driver task.
type Volume<'sys, S> = FileSystem<RemoteBlockDevice<'sys, S, SECTOR>, SECTOR, 4>;

/// The supervisor: the restart policy of the manifest.
pub struct Supervisor;

impl Task for Supervisor {
    type Handles = SupervisorHandles;

    fn run<S: Sys>(sys: &S, _start: Start, timer: Timer<S>, _handles: SupervisorHandles) {
        let policy = Policy::from_declarations(
            ids::FAULT_BITS,
            ids::TASK_COUNT,
            &ids::RESTART_TIMES,
            &ids::RESTART_WINDOWS_S,
        );
        hs_sophron_supervisor::run(sys, timer, &policy);
    }
}

/// Gives the sample with sequence `sequence`: a turn about the vertical axis at 0.5 rad/s.
fn sample(sequence: u32, time_us: u64) -> Attitude {
    let angle = 0.25 * f64::from(sequence) * 0.01;
    let scale = 1_000_000.0;
    #[allow(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "a component of a unit quaternion in millionths is bounded by one million"
    )]
    let quaternion = [
        (libm::cos(angle) * scale) as i32,
        0,
        0,
        (libm::sin(angle) * scale) as i32,
    ];
    Attitude {
        sequence,
        time_us,
        quaternion,
    }
}

/// The sensor: publishes [`SAMPLES`] samples at 100 Hz, and then waits.
pub struct Sensor;

impl Task for Sensor {
    type Handles = SensorHandles;

    fn run<S: Sys>(sys: &S, _start: Start, mut timer: Timer<S>, mut handles: SensorHandles) {
        let mut deadline = sys.now_us();
        for sequence in 0..SAMPLES {
            deadline += SAMPLE_PERIOD_US;
            timer.arm(deadline);
            sys.recv(timer.bit(), false);
            handles
                .attitude_writer
                .push(&sample(sequence, sys.now_us()));
        }
        sys.log("sensor_published", i64::from(SAMPLES));
        loop {
            sys.recv(0, false);
        }
    }
}

/// The account of the recorder.
#[derive(Clone, Copy, Debug, Default)]
struct Account {
    recorded: u32,
    /// The samples that the sensor published before the reader of the recorder existed. The reader
    /// starts at the next push, so the ring does not count them as lost.
    before_start: u32,
    finished: bool,
}

/// The recorder: writes each sample of the ring as a JSON message of an MCAP recording.
pub struct Recorder;

impl Task for Recorder {
    type Handles = RecorderHandles;

    fn run<S: Sys>(sys: &S, _start: Start, mut timer: Timer<S>, mut handles: RecorderHandles) {
        let mut volume: Volume<'_, S> = FileSystem::new(RemoteBlockDevice::new(sys, ids::STORAGE));
        mount_or_format(&mut volume);
        let options = OpenOptions::new().create(true).write(true).truncate(true);
        let mut file = volume
            .open(RECORDING, options)
            .expect("create the recording");
        let mut buffer = [0u8; BUFFER_BYTES];
        let mut writer = Writer::new(&mut buffer);
        preamble(&mut writer);
        let mut account = Account::default();
        let mut deadline = volume.dev_mut().sys().now_us();
        while !account.finished {
            deadline += DRAIN_PERIOD_US;
            let sys = volume.dev_mut().sys();
            timer.arm(deadline);
            sys.recv(timer.bit(), false);
            drain(
                &mut handles,
                &mut writer,
                &mut file,
                &mut volume,
                &mut account,
            );
        }
        writer.finish().expect("the closing records fit");
        write_out(&mut writer, &mut file, &mut volume);
        file.close(&mut volume).expect("close the recording");
        let dropped = account.before_start.saturating_add(lost(&handles));
        let sys = volume.dev_mut().sys();
        sys.log("recorder_recorded", i64::from(account.recorded));
        sys.log("recorder_dropped", i64::from(dropped));
        sys.log("recorder_closed", 1);
        loop {
            volume.dev_mut().sys().recv(0, false);
        }
    }
}

/// Mounts the volume, and formats it when it does not mount (SPH-LIB-EXFAT-006).
fn mount_or_format<S: Sys>(volume: &mut Volume<'_, S>) {
    if volume.mount().is_ok() {
        return;
    }
    let device = volume.dev_mut();
    let sectors = device.size().expect("the size of the volume") / SECTOR as u64;
    hs_sophron_storage::format::format(device, sectors, VOLUME_SERIAL, VOLUME_LABEL)
        .expect("format");
    device.sys().log("recorder_formatted", 1);
    volume.mount().expect("mount the formatted volume");
}

/// Writes the records that open the recording.
fn preamble(writer: &mut Writer<'_>) {
    writer.magic().expect("magic");
    writer
        .header("sophron", "sophron/demo-recorder")
        .expect("header");
    writer
        .metadata("provenance", |map| {
            map.entry("software", "hs-sophron-demo-recorder")
        })
        .expect("metadata");
    writer
        .schema(SCHEMA, "Attitude", "jsonschema", ATTITUDE_SCHEMA)
        .expect("schema");
    writer
        .channel(ATTITUDE_CHANNEL, |_| Ok(()))
        .expect("channel");
}

/// Reads each sample that the ring holds, and records it.
fn drain<S: Sys>(
    handles: &mut RecorderHandles,
    writer: &mut Writer<'_>,
    file: &mut File,
    volume: &mut Volume<'_, S>,
    account: &mut Account,
) {
    loop {
        let value = match handles.attitude_reader.read() {
            RingRead::Value(value) => value,
            RingRead::Retry => continue,
            RingRead::Empty => return,
        };
        if account.recorded == 0 {
            // The sequence of a sample is its push number, so the first sample less the pushes that
            // the ring overwrote before it gives the pushes before the reader existed.
            account.before_start = value.sequence.saturating_sub(lost(handles));
        }
        record(&value, writer, file, volume);
        account.recorded += 1;
        account.finished = value.sequence + 1 == SAMPLES;
    }
}

/// Gives the number of samples that the ring overwrote before the recorder read them.
fn lost(handles: &RecorderHandles) -> u32 {
    u32::try_from(handles.attitude_reader.lost()).unwrap_or(u32::MAX)
}

/// Adds one message, and writes the buffer out first when the message does not fit.
fn record<S: Sys>(
    value: &Attitude,
    writer: &mut Writer<'_>,
    file: &mut File,
    volume: &mut Volume<'_, S>,
) {
    let mut json = [0u8; MAX_JSON];
    let len = attitude(value, &mut json).expect("the text of a sample fits");
    let time_ns = value.time_us.saturating_mul(1_000);
    let payload = json.get(..len).unwrap_or_default();
    let header = MessageHeader {
        channel_id: CHANNEL,
        sequence: value.sequence,
        log_time_ns: time_ns,
        publish_time_ns: time_ns,
    };
    if writer.message(header, payload).is_err() {
        write_out(writer, file, volume);
        writer
            .message(header, payload)
            .expect("a message fits an empty buffer");
    }
    if writer.remaining() < WRITE_OUT_BELOW {
        write_out(writer, file, volume);
    }
}

/// Writes the buffer to the file, and empties it.
fn write_out<S: Sys>(writer: &mut Writer<'_>, file: &mut File, volume: &mut Volume<'_, S>) {
    file.write(volume, writer.written())
        .expect("write the recording");
    writer.reset();
}
