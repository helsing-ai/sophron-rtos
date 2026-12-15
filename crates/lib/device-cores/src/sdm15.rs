// @relation(SPH-LIB-DEV-081, SPH-LIB-DEV-082, SPH-LIB-DEV-083, SPH-LIB-DEV-084, SPH-LIB-DEV-085, SPH-LIB-DEV-001, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-034, SPH-LIB-DEV-036, SPH-LIB-DEV-037, SPH-LIB-DEV-040, SPH-LIB-DEV-059, SPH-LIB-DEV-065, SPH-LIB-DEV-067, SPH-LIB-DEV-068, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The serial protocol of the YDLIDAR SDM15 single-point LIDAR (SPH-LIB-DEV-081).
//!
//! The module holds no UART type, no executor and no allocation (SPH-LIB-DEV-001). The task that
//! owns the UART gives each received byte to a [`Decoder`]. It gives each frame that the decoder
//! returns to [`StartSequence::update`], which runs the start sequence and then gives each scan
//! frame as a [`ScanSample`]. It sends the bytes that the sequence asks for, and converts each
//! sample with [`ScanSample::distance`] into the [`Distance`] sample type (SPH-LIB-DEV-040).
//!
//! The facts of the protocol come from the YDLIDAR SDM15 Development Manual V0.1.2. A section
//! number in this module is a section of that manual. The ranging distance comes from the YDLIDAR
//! SDM15 Data Sheet V0.1.5, chart 1.
//!
//! # Frame (SPH-LIB-DEV-082)
//!
//! A frame is the header, a command byte, a length byte, the payload and a checksum (section 2.3).
//! The text of the manual says that the header is "unified as 0x55AA". Each example of the manual
//! shows the byte `AA` first and the byte `55` second, so the bytes on the wire are `AA`, `55`. The
//! value 0x55AA is the little-endian reading of those two bytes. The checksum is the low byte of
//! the sum of each earlier byte of the frame, the header included. The frame `AA 55 60 00` has the
//! checksum `5F`.
//!
//! # Decoder (SPH-LIB-DEV-082)
//!
//! The decoder takes one byte at a time. It gives a [`Frame`] when it has a whole frame with a good
//! checksum. It takes the length of the payload from the length byte, so a payload byte that is
//! `AA` or `55` never starts a header. The payload buffer holds [`MAX_PAYLOAD_LEN`] = 34 bytes,
//! which is the longest reply of the part (the self-test reply, section 3.4).
//!
//! The decoder refuses a frame in two cases:
//!
//! - The length byte is above 34. The decoder refuses at the length byte. It does not wait for a
//!   payload that it cannot hold.
//! - The checksum byte is not the low byte of the sum of the earlier bytes.
//!
//! After a refusal the decoder looks for the next header. It reads again each byte that can start
//! a header: the checksum byte of a frame with a wrong checksum, and the command byte and the
//! length byte of a frame with a length that is too large. A header that follows `AA` keeps the
//! decoder at the second header byte, so the stream `AA AA 55` holds a header.
//!
//! The decoder does not read again the payload bytes of a refused frame. A frame with a corrupt
//! length byte that is below 35 takes the bytes that follow it, up to one frame of 39 bytes, and
//! the checksum refuses it. A frame that starts inside those bytes is lost.
//!
//! The checksum has 8 bits, so a corrupt frame passes it with a probability of 1 in 256. The typed
//! messages check the command and the length of each frame again.
//!
//! # Messages
//!
//! A scan sample comes only from the command 0x60 with a length of 4 (SPH-LIB-DEV-084). The reply
//! to the command 0x62 has 20 bytes (section 3.3). The sources give different layouts for its
//! bytes 1 to 3:
//!
//! | Source | Byte 1 | Byte 2 | Byte 3 |
//! | --- | --- | --- | --- |
//! | Text of section 3.3 | firmware version | hardware version, low byte (major) | hardware version, high byte (minor) |
//! | Figure of section 3.3 | firmware version | firmware version | hardware version |
//! | Manufacturer SDK | hardware version | firmware major | firmware minor |
//!
//! The byte 0 is the model, and the bytes 4 to 19 are the serial number, in each source.
//! [`DeviceInfo`] gives the bytes 1 to 3 as they are, and states no meaning for them.
//!
//! # Identity and self-test (SPH-LIB-DEV-031, SPH-LIB-DEV-059, SPH-LIB-DEV-083)
//!
//! The part has no register, so the module does not implement the `Sensor` trait. The start
//! sequence asks for the device information and refuses a model other than [`MODEL_SDM15`]. It
//! runs the self-test of the part and refuses a result other than [`SELF_TEST_PASS`]. The manual
//! gives no limits and no meaning for the self-test data.
//!
//! # Freshness (SPH-LIB-DEV-034)
//!
//! Each scan frame is one new measurement, and the part sends it one time, so a sample never comes
//! twice. The part sends no frame when it has no measurement, and the sequence then gives
//! [`Output::Wait`].
//!
//! # Range (SPH-LIB-DEV-036, SPH-LIB-DEV-084)
//!
//! The ranging distance of the part is 50 mm to 15000 mm (data sheet, chart 1).
//! [`ScanSample::distance`] refuses a distance outside it with [`RangeError`]. A [`ScanSample`]
//! keeps the value that the part sent, for example 0, whose meaning the manual does not state. The
//! distance is an unsigned 16-bit value of the frame, so it has no saturation code.
//!
//! # Steps and waits (SPH-LIB-DEV-065, SPH-LIB-DEV-067, SPH-LIB-DEV-068, SPH-LIB-DEV-085)
//!
//! The start sequence reads no clock: the caller gives the time of each call. The manual gives no
//! time, so each bound is two times the longest time that a source gives, and each constant states
//! its source. The stop step ends in one of two ways:
//!
//! - The stop echo arrives. The sequence waits [`STOP_SETTLE_MS`] and goes on. It drops each frame
//!   that arrives in that time, as the manufacturer SDK flushes the serial port after its wait.
//! - No frame arrives for [`STOP_QUIET_MS`]. The part is idle, and the sequence goes on.
//!
//! A frame that is not the echo, for example a scan frame, restarts the quiet period. If a frame
//! arrives [`STOP_BOUND_MS`] or more after the stop command, the part ignores it, and the sequence
//! fails with [`StartError::StopIgnored`]. A part that sent no frame for the quiet period is idle,
//! also when the quiet period ends after the bound. Each other command waits up to [`REPLY_BOUND_MS`] for its
//! reply. The sequence never repeats a command: a failure is final, and the caller makes a new
//! sequence.
//!
//! # Blocking time (SPH-LIB-DEV-037)
//!
//! No function of the module blocks or waits. [`Decoder::push`] and [`StartSequence::update`] each
//! handle one byte or one frame and return. The start sequence ends at most
//! [`STOP_BOUND_MS`] + [`STOP_QUIET_MS`] + 4 × [`REPLY_BOUND_MS`] = 20 200 ms after its first call,
//! when the caller calls it at least at the end of each wait.
//! The part has no FIFO.
//!
//! # Configuration of the part
//!
//! The sequence sets the output frequency to 1000 Hz. It does not set the filter, the baud rate or
//! the data format, so the part keeps the values that it holds. A part in the Pixhawk data format
//! sends no standard scan frame, and the sequence then fails at the start step.

use crate::sensor::Distance;

/// The first byte of the header.
pub const HEADER_FIRST: u8 = 0xAA;
/// The second byte of the header.
pub const HEADER_SECOND: u8 = 0x55;
/// The number of bytes of a frame with no payload: the header, the command, the length and the
/// checksum.
pub const OVERHEAD_LEN: usize = 5;
/// The length of the longest payload that the part sends: the 34 bytes of the self-test reply
/// (section 3.4).
pub const MAX_PAYLOAD_LEN: usize = 34;

/// A frame that passed the check of the checksum. The payload is in the buffer of the decoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame<'a> {
    /// The command byte. A reply carries the command that it answers.
    pub command: u8,
    /// The payload. Its length is at most [`MAX_PAYLOAD_LEN`].
    pub payload: &'a [u8],
}

/// A command of the part (section 2.2, chart 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Command {
    /// Start the scan. The part answers with scan frames until it gets the stop command.
    StartScan = 0x60,
    /// Stop the scan. The part answers with the same frame.
    StopScan = 0x61,
    /// Get the device information.
    DeviceInfo = 0x62,
    /// Run the self-test.
    SelfTest = 0x63,
    /// Set the output frequency. The data is one [`OutputFrequency`] code.
    SetFrequency = 0x64,
    /// Switch the filter on or off. The data is 1 byte: 0 for off, 1 for on.
    SetFilter = 0x65,
    /// Set the baud rate. The data is 1 byte. The new rate takes effect after a power cycle.
    SetBaudRate = 0x66,
    /// Set the data format. The data is 1 byte: 0 for standard, 1 for the Pixhawk string.
    SetFormat = 0x67,
    /// Restore the factory settings.
    FactoryReset = 0x68,
}

impl Command {
    /// Each command.
    pub const ALL: [Command; 9] = [
        Command::StartScan,
        Command::StopScan,
        Command::DeviceInfo,
        Command::SelfTest,
        Command::SetFrequency,
        Command::SetFilter,
        Command::SetBaudRate,
        Command::SetFormat,
        Command::FactoryReset,
    ];

    /// The command byte.
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// The length of the data that the command carries: 1 byte for a command that sets a value
    /// (sections 3.5 to 3.8), and no data for each other command.
    pub fn request_len(self) -> usize {
        let sets_value =
            (Command::SetFrequency.code()..=Command::SetFormat.code()).contains(&self.code());
        usize::from(sets_value)
    }
}

/// An output frequency of the part, with the code of the frequency command (section 3.5, chart 4).
/// The default of the part is 100 Hz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum OutputFrequency {
    /// 10 Hz.
    Hz10 = 0,
    /// 100 Hz.
    Hz100 = 1,
    /// 200 Hz.
    Hz200 = 2,
    /// 500 Hz.
    Hz500 = 3,
    /// 1000 Hz.
    Hz1000 = 4,
    /// 1800 Hz.
    Hz1800 = 5,
}

impl OutputFrequency {
    /// Each output frequency.
    pub const ALL: [OutputFrequency; 6] = [
        OutputFrequency::Hz10,
        OutputFrequency::Hz100,
        OutputFrequency::Hz200,
        OutputFrequency::Hz500,
        OutputFrequency::Hz1000,
        OutputFrequency::Hz1800,
    ];

    /// The code in the data of the frequency command.
    pub const fn code(self) -> u8 {
        self as u8
    }
}

/// The checksum of a run of bytes: the low byte of their sum.
pub const fn checksum(bytes: &[u8]) -> u8 {
    let mut rest = bytes;
    let mut sum = 0u8;
    // HA-ALLOW(HA-BOUNDED-LOOP): each pass removes one byte from `rest`.
    while let [first, tail @ ..] = rest {
        sum = sum.wrapping_add(*first);
        rest = tail;
    }
    sum
}

/// Writes the frame of `command` with `data` to the start of `out`, and gives its length.
///
/// It gives `None` when the length of `data` is not the length that the command carries
/// ([`Command::request_len`]), and when `out` is too short. A refused call leaves `out` unchanged.
pub fn encode(command: Command, data: &[u8], out: &mut [u8]) -> Option<usize> {
    if data.len() != command.request_len() {
        return None;
    }
    let Ok(length) = u8::try_from(data.len()) else {
        return None;
    };
    let total = OVERHEAD_LEN.saturating_add(data.len());
    let Some(frame) = out.get_mut(..total) else {
        return None;
    };
    let Some((sum, body)) = frame.split_last_mut() else {
        return None;
    };
    let Some((head, payload)) = body.split_first_chunk_mut::<4>() else {
        return None;
    };
    *head = [HEADER_FIRST, HEADER_SECOND, command.code(), length];
    for (slot, byte) in payload.iter_mut().zip(data) {
        *slot = *byte;
    }
    *sum = checksum(body);
    Some(total)
}

/// The frame of a command that carries no data.
const fn empty_frame(command: Command) -> [u8; OVERHEAD_LEN] {
    let sum = checksum(&[HEADER_FIRST, HEADER_SECOND, command.code(), 0]);
    [HEADER_FIRST, HEADER_SECOND, command.code(), 0, sum]
}

/// The frame that sets the output frequency.
pub const fn set_frequency_frame(frequency: OutputFrequency) -> [u8; OVERHEAD_LEN + 1] {
    let command = Command::SetFrequency.code();
    let sum = checksum(&[HEADER_FIRST, HEADER_SECOND, command, 1, frequency.code()]);
    [
        HEADER_FIRST,
        HEADER_SECOND,
        command,
        1,
        frequency.code(),
        sum,
    ]
}

/// The frame that starts the scan: `AA 55 60 00 5F` (section 3.1).
pub const START_SCAN: [u8; OVERHEAD_LEN] = empty_frame(Command::StartScan);
/// The frame that stops the scan: `AA 55 61 00 60` (section 3.2).
pub const STOP_SCAN: [u8; OVERHEAD_LEN] = empty_frame(Command::StopScan);
/// The frame that gets the device information: `AA 55 62 00 61` (section 3.3).
pub const DEVICE_INFO: [u8; OVERHEAD_LEN] = empty_frame(Command::DeviceInfo);
/// The frame that runs the self-test: `AA 55 63 00 62` (section 3.4).
pub const SELF_TEST: [u8; OVERHEAD_LEN] = empty_frame(Command::SelfTest);
/// The frame that sets the output frequency to 1000 Hz: `AA 55 64 01 04 68` (section 3.5).
pub const SET_FREQUENCY_1000_HZ: [u8; OVERHEAD_LEN + 1] =
    set_frequency_frame(OutputFrequency::Hz1000);

/// The position of the command byte, counted from the byte after the header.
const POSITION_COMMAND: usize = 0;
/// The position of the length byte.
const POSITION_LENGTH: usize = 1;
/// The position of the first payload byte.
const POSITION_PAYLOAD: usize = 2;
/// The sum of the two header bytes: the start of the checksum.
const HEADER_SUM: u8 = HEADER_FIRST.wrapping_add(HEADER_SECOND);

/// Where the decoder is in a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
enum DecoderState {
    /// The decoder looks for the first header byte.
    Hunt,
    /// The first header byte arrived.
    Header,
    /// The header arrived. The next bytes are the command, the length, the payload and the
    /// checksum.
    Body,
}

/// The number of frames that the decoder refused, for each cause. Each count stops at `u32::MAX`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Refused {
    /// The frames with a length above [`MAX_PAYLOAD_LEN`].
    pub length: u32,
    /// The frames with a wrong checksum.
    pub checksum: u32,
}

/// The decoder of the frames of the part.
#[derive(Clone, Debug)]
pub struct Decoder {
    state: DecoderState,
    position: usize,
    command: u8,
    length: usize,
    sum: u8,
    payload: [u8; MAX_PAYLOAD_LEN],
    refused: Refused,
}

impl Default for Decoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Decoder {
    /// A decoder that looks for a header.
    pub const fn new() -> Self {
        Self {
            state: DecoderState::Hunt,
            position: POSITION_COMMAND,
            command: 0,
            length: 0,
            sum: 0,
            payload: [0; MAX_PAYLOAD_LEN],
            refused: Refused {
                length: 0,
                checksum: 0,
            },
        }
    }

    /// The number of frames that the decoder refused.
    pub const fn refused(&self) -> Refused {
        self.refused
    }

    /// Takes one byte of the stream. It gives the frame that this byte completes, if any. The frame
    /// borrows the payload buffer, so the caller reads it before the next call.
    pub fn push(&mut self, byte: u8) -> Option<Frame<'_>> {
        if self.state != DecoderState::Body {
            self.search(byte);
            return None;
        }
        self.push_body(byte)
    }

    /// Takes a byte while the decoder looks for a header.
    fn search(&mut self, byte: u8) {
        if self.state == DecoderState::Header && byte == HEADER_SECOND {
            self.state = DecoderState::Body;
            self.position = POSITION_COMMAND;
            self.length = 0;
            self.sum = HEADER_SUM;
        } else if byte == HEADER_FIRST {
            self.state = DecoderState::Header;
        } else {
            self.state = DecoderState::Hunt;
        }
    }

    /// Takes a byte after the header.
    fn push_body(&mut self, byte: u8) -> Option<Frame<'_>> {
        if self.position == POSITION_COMMAND {
            self.command = byte;
            self.add(byte);
        } else if self.position == POSITION_LENGTH {
            self.take_length(byte);
        } else if self.position < POSITION_PAYLOAD.saturating_add(self.length) {
            self.take_payload(byte);
        } else {
            return self.finish(byte);
        }
        None
    }

    /// Adds a byte to the checksum and moves to the next position.
    fn add(&mut self, byte: u8) {
        self.sum = self.sum.wrapping_add(byte);
        self.position = self.position.saturating_add(1);
    }

    fn take_length(&mut self, byte: u8) {
        let length = usize::from(byte);
        if length > MAX_PAYLOAD_LEN {
            self.refuse_length();
            // The command byte and the length byte can each start a header.
            self.search(self.command);
            self.search(byte);
        } else {
            self.length = length;
            self.add(byte);
        }
    }

    fn take_payload(&mut self, byte: u8) {
        let index = self.position.saturating_sub(POSITION_PAYLOAD);
        if let Some(slot) = self.payload.get_mut(index) {
            *slot = byte;
            self.add(byte);
        } else {
            self.refuse_length();
        }
    }

    /// Ends the frame at the checksum byte.
    fn finish(&mut self, byte: u8) -> Option<Frame<'_>> {
        let good = byte == self.sum;
        self.state = DecoderState::Hunt;
        if !good {
            self.refused.checksum = self.refused.checksum.saturating_add(1);
            // The checksum byte can start a header.
            self.search(byte);
            return None;
        }
        // `take_length` keeps the length within the buffer, so the decoder never returns here.
        let Some(payload) = self.payload.get(..self.length) else {
            return None;
        };
        Some(Frame {
            command: self.command,
            payload,
        })
    }

    /// Refuses the frame because its length is above the buffer, and looks for a header.
    fn refuse_length(&mut self) {
        self.refused.length = self.refused.length.saturating_add(1);
        self.state = DecoderState::Hunt;
    }
}

/// The length of the payload of a scan frame: the distance, the intensity and the disturb value
/// (section 3.1).
pub const DISTANCE_PAYLOAD_LEN: usize = 4;
/// The length of the payload of the device information (section 3.3).
pub const DEVICE_INFO_PAYLOAD_LEN: usize = 20;
/// The length of the serial number (section 3.3).
pub const SERIAL_LEN: usize = 16;
/// The length of the version bytes of the device information, after the model.
pub const VERSION_LEN: usize = 3;
/// The model code of the SDM15 (section 3.3).
pub const MODEL_SDM15: u8 = 160;
/// The length of the payload of the self-test result (section 3.4).
pub const SELF_TEST_PAYLOAD_LEN: usize = 34;
/// The length of the self-test data (section 3.4, chart 3).
pub const SELF_TEST_DATA_LEN: usize = 32;
/// The self-test result of a part that passed (section 3.4).
pub const SELF_TEST_PASS: u8 = 1;

/// The shortest distance that the part measures, in mm (data sheet V0.1.5, chart 1).
pub const MIN_DISTANCE_MM: u16 = 50;
/// The longest distance that the part measures, in mm, for a target of 80 % reflectivity (data
/// sheet V0.1.5, chart 1).
pub const MAX_DISTANCE_MM: u16 = 15_000;
/// Millimetres in one metre.
const MM_PER_METRE: f32 = 1000.0;

/// A distance outside the ranging distance of the part (SPH-LIB-DEV-084).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RangeError {
    /// The distance that the part sent, in mm.
    pub distance_mm: u16,
}

/// The reason that a frame is not the message that the decoder expects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// The command byte is not the command of the message.
    WrongCommand,
    /// The length of the payload is not the length of the message.
    WrongLength,
}

/// The content of one scan frame in the standard data format (section 3.1), as the part sends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanSample {
    /// The distance, in mm. The first two payload bytes, little-endian.
    pub distance_mm: u16,
    /// The intensity of the return. The third payload byte.
    pub intensity: u8,
    /// The interference value, which the manual calls "disturb". The fourth payload byte.
    pub disturb: u8,
}

impl ScanSample {
    /// Gives the distance in metres as a [`Distance`] sample. A distance below
    /// [`MIN_DISTANCE_MM`] or above [`MAX_DISTANCE_MM`] is outside the ranging distance of the part
    /// and gives [`RangeError`].
    pub fn distance(&self) -> Result<Distance, RangeError> {
        let in_range = (MIN_DISTANCE_MM..=MAX_DISTANCE_MM).contains(&self.distance_mm);
        if !in_range {
            return Err(RangeError {
                distance_mm: self.distance_mm,
            });
        }
        Ok(Distance {
            distance_meters: f32::from(self.distance_mm) / MM_PER_METRE,
        })
    }

    /// Reads a scan sample from a frame of the command 0x60 with a payload of 4 bytes.
    pub fn from_frame(frame: Frame<'_>) -> Result<Self, FrameError> {
        if frame.command != Command::StartScan.code() {
            return Err(FrameError::WrongCommand);
        }
        let Ok([low, high, intensity, disturb]) =
            <[u8; DISTANCE_PAYLOAD_LEN]>::try_from(frame.payload)
        else {
            return Err(FrameError::WrongLength);
        };
        Ok(Self {
            distance_mm: u16::from_le_bytes([low, high]),
            intensity,
            disturb,
        })
    }
}

/// The device information (section 3.3). The layout of the bytes 1 to 3 is in the module
/// documentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    /// The model code. The SDM15 is [`MODEL_SDM15`].
    pub model: u8,
    /// The bytes 1 to 3 of the payload, as the part sends them.
    pub version_bytes: [u8; VERSION_LEN],
    /// The serial number: the bytes 4 to 19 of the payload.
    pub serial: [u8; SERIAL_LEN],
}

impl DeviceInfo {
    /// Reads the device information from a frame of the command 0x62 with a payload of 20 bytes.
    pub fn from_frame(frame: Frame<'_>) -> Result<Self, FrameError> {
        if frame.command != Command::DeviceInfo.code() {
            return Err(FrameError::WrongCommand);
        }
        let Some((&model, rest)) = frame.payload.split_first() else {
            return Err(FrameError::WrongLength);
        };
        let Some((version, serial)) = rest.split_first_chunk::<VERSION_LEN>() else {
            return Err(FrameError::WrongLength);
        };
        let Ok(serial) = <[u8; SERIAL_LEN]>::try_from(serial) else {
            return Err(FrameError::WrongLength);
        };
        Ok(Self {
            model,
            version_bytes: *version,
            serial,
        })
    }

    /// True when the model code is that of the SDM15.
    pub const fn is_sdm15(&self) -> bool {
        self.model == MODEL_SDM15
    }
}

/// The result of the self-test (section 3.4, chart 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelfTest {
    /// The result byte: [`SELF_TEST_PASS`] for a pass, 0 for abnormal.
    pub result: u8,
    /// The error code. The manual gives no meaning for it.
    pub error_code: u8,
    /// The self-test data. The manual gives no meaning for it.
    pub data: [u8; SELF_TEST_DATA_LEN],
}

impl SelfTest {
    /// Reads the self-test result from a frame of the command 0x63 with a payload of 34 bytes.
    pub fn from_frame(frame: Frame<'_>) -> Result<Self, FrameError> {
        if frame.command != Command::SelfTest.code() {
            return Err(FrameError::WrongCommand);
        }
        let Some((&result, rest)) = frame.payload.split_first() else {
            return Err(FrameError::WrongLength);
        };
        let Some((&error_code, data)) = rest.split_first() else {
            return Err(FrameError::WrongLength);
        };
        let Ok(data) = <[u8; SELF_TEST_DATA_LEN]>::try_from(data) else {
            return Err(FrameError::WrongLength);
        };
        Ok(Self {
            result,
            error_code,
            data,
        })
    }

    /// True when the part passed. Only the result 1 is a pass: the result 0 is abnormal, and the
    /// manual gives no other value.
    pub const fn passed(&self) -> bool {
        self.result == SELF_TEST_PASS
    }
}

/// The wait after the stop echo, in ms. The manufacturer SDK waits 10 ms after the reply to the
/// stop command, and the manual gives no time. The part needs this time to enter the idle mode
/// before it accepts the next command.
pub const STOP_SETTLE_MS: u64 = 10;
/// The time with no frame after the stop command that shows an idle part, in ms. The part gives at
/// least 10 scan frames each second (data sheet, chart 1), so the longest interval between two
/// scan frames is 100 ms. This is two times that interval.
pub const STOP_QUIET_MS: u64 = 200;
/// The longest time after the stop command in which scan frames can still arrive, in ms. The
/// manufacturer SDK waits at most 2000 ms for a reply to a command. This is two times that time.
pub const STOP_BOUND_MS: u64 = 4000;
/// The longest time for a reply to a command, and for the first scan frame, in ms. This is two
/// times the 2000 ms of the manufacturer SDK. The manual gives no time for the self-test, and no
/// source states one, so the sequence assumes that the self-test ends inside this time.
pub const REPLY_BOUND_MS: u64 = 4000;

/// A step of the sequence, as the errors name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The stop step.
    Stop,
    /// The wait for the device information.
    DeviceInfo,
    /// The wait for the self-test result.
    SelfTest,
    /// The wait for the echo of the frequency command.
    SetFrequency,
    /// The wait for the first scan frame.
    StartScan,
}

impl Stage {
    /// Each stage.
    pub const ALL: [Stage; 5] = [
        Stage::Stop,
        Stage::DeviceInfo,
        Stage::SelfTest,
        Stage::SetFrequency,
        Stage::StartScan,
    ];
}

/// The reason that the sequence failed. A failure is final.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartError {
    /// Frames still arrived [`STOP_BOUND_MS`] after the stop command.
    StopIgnored,
    /// No reply arrived in [`REPLY_BOUND_MS`].
    NoReply(Stage),
    /// A frame of another command arrived while the sequence waited for its reply.
    UnexpectedFrame(Stage),
    /// The reply has the right command and a wrong length or a wrong value.
    BadReply(Stage),
    /// The model code is not that of the SDM15. The value is the code that the part gave.
    WrongModel(u8),
    /// The self-test result is not 1.
    SelfTestFailed {
        /// The result byte of the part.
        result: u8,
        /// The error code of the part.
        error_code: u8,
    },
}

/// What the caller does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// Send these bytes to the part.
    Send(&'static [u8]),
    /// Do nothing until the next frame or the next tick.
    Wait,
    /// The part scans, and this is a distance of a scan frame.
    Sample(ScanSample),
    /// The sequence failed.
    Failed(StartError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SequenceState {
    /// No command is sent yet.
    Begin,
    /// The stop command is sent.
    Stopping {
        quiet_until_ms: u64,
        give_up_ms: u64,
    },
    /// The stop echo arrived.
    Settling { until_ms: u64 },
    /// A command is sent, and its reply is not here.
    Waiting { stage: Stage, give_up_ms: u64 },
    /// The first scan frame arrived.
    Scanning,
    /// The sequence failed.
    Failed(StartError),
}

/// The state machine of the start sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartSequence {
    state: SequenceState,
}

impl Default for StartSequence {
    fn default() -> Self {
        Self::new()
    }
}

/// The error for a frame that is not the expected reply.
fn classify<T>(stage: Stage, result: Result<T, FrameError>) -> StartError {
    if let Err(FrameError::WrongCommand) = result {
        StartError::UnexpectedFrame(stage)
    } else {
        StartError::BadReply(stage)
    }
}

impl StartSequence {
    /// A sequence that has sent nothing. The first call of [`StartSequence::update`] gives the stop
    /// command.
    pub const fn new() -> Self {
        Self {
            state: SequenceState::Begin,
        }
    }

    /// True after the first scan frame.
    pub fn is_scanning(&self) -> bool {
        self.state == SequenceState::Scanning
    }

    /// Advances the sequence with the frame that arrived, if any, at the time `now_ms`. The time
    /// is any counter in ms that does not go back. The first call ignores its frame, because the
    /// frame is older than the stop command.
    pub fn update(&mut self, frame: Option<Frame<'_>>, now_ms: u64) -> Output {
        let output = self.advance(frame, now_ms);
        if let Output::Failed(error) = output {
            self.state = SequenceState::Failed(error);
        }
        output
    }

    fn advance(&mut self, frame: Option<Frame<'_>>, now_ms: u64) -> Output {
        if let SequenceState::Failed(error) = self.state {
            Output::Failed(error)
        } else if let SequenceState::Begin = self.state {
            self.begin(now_ms)
        } else if let SequenceState::Stopping {
            quiet_until_ms,
            give_up_ms,
        } = self.state
        {
            self.stopping(quiet_until_ms, give_up_ms, frame, now_ms)
        } else if let SequenceState::Settling { until_ms } = self.state {
            self.settling(until_ms, now_ms)
        } else if let SequenceState::Waiting { stage, give_up_ms } = self.state {
            self.waiting(stage, give_up_ms, frame, now_ms)
        } else {
            Self::scanning(frame)
        }
    }

    fn begin(&mut self, now_ms: u64) -> Output {
        self.state = SequenceState::Stopping {
            quiet_until_ms: now_ms.saturating_add(STOP_QUIET_MS),
            give_up_ms: now_ms.saturating_add(STOP_BOUND_MS),
        };
        Output::Send(&STOP_SCAN)
    }

    fn stopping(
        &mut self,
        quiet_until_ms: u64,
        give_up_ms: u64,
        frame: Option<Frame<'_>>,
        now_ms: u64,
    ) -> Output {
        // With no frame only the quiet time decides: a part that sent no frame for the quiet time
        // is idle, also after the bound. A frame at or after the bound fails in `stopping_frame`.
        if let Some(frame) = frame {
            self.stopping_frame(frame, give_up_ms, now_ms)
        } else if now_ms >= quiet_until_ms {
            self.send(Stage::DeviceInfo, &DEVICE_INFO, now_ms)
        } else {
            Output::Wait
        }
    }

    /// Takes a frame while the sequence waits for the part to go idle.
    fn stopping_frame(&mut self, frame: Frame<'_>, give_up_ms: u64, now_ms: u64) -> Output {
        let is_echo = frame.command == Command::StopScan.code() && frame.payload.is_empty();
        if is_echo {
            self.state = SequenceState::Settling {
                until_ms: now_ms.saturating_add(STOP_SETTLE_MS),
            };
            Output::Wait
        } else if now_ms >= give_up_ms {
            Output::Failed(StartError::StopIgnored)
        } else {
            self.state = SequenceState::Stopping {
                quiet_until_ms: now_ms.saturating_add(STOP_QUIET_MS),
                give_up_ms,
            };
            Output::Wait
        }
    }

    // A frame in the settle time is dropped, as the manufacturer SDK flushes the serial port after
    // its wait: a part that scanned can send one more frame after the echo.
    fn settling(&mut self, until_ms: u64, now_ms: u64) -> Output {
        if now_ms >= until_ms {
            self.send(Stage::DeviceInfo, &DEVICE_INFO, now_ms)
        } else {
            Output::Wait
        }
    }

    /// Sends a command and waits for its reply.
    fn send(&mut self, stage: Stage, bytes: &'static [u8], now_ms: u64) -> Output {
        self.state = SequenceState::Waiting {
            stage,
            give_up_ms: now_ms.saturating_add(REPLY_BOUND_MS),
        };
        Output::Send(bytes)
    }

    fn waiting(
        &mut self,
        stage: Stage,
        give_up_ms: u64,
        frame: Option<Frame<'_>>,
        now_ms: u64,
    ) -> Output {
        if let Some(frame) = frame {
            self.reply(stage, frame, now_ms)
        } else if now_ms >= give_up_ms {
            Output::Failed(StartError::NoReply(stage))
        } else {
            Output::Wait
        }
    }

    /// Takes the frame that arrived while the sequence waits for the reply of `stage`.
    fn reply(&mut self, stage: Stage, frame: Frame<'_>, now_ms: u64) -> Output {
        if stage == Stage::DeviceInfo {
            self.device_info_reply(frame, now_ms)
        } else if stage == Stage::SelfTest {
            self.self_test_reply(frame, now_ms)
        } else if stage == Stage::SetFrequency {
            self.frequency_reply(frame, now_ms)
        } else if stage == Stage::StartScan {
            self.first_scan_reply(frame)
        } else {
            // The stop step has its own state, so no reply waits at this stage.
            Output::Failed(StartError::BadReply(stage))
        }
    }

    fn device_info_reply(&mut self, frame: Frame<'_>, now_ms: u64) -> Output {
        let result = DeviceInfo::from_frame(frame);
        let Ok(info) = result else {
            return Output::Failed(classify(Stage::DeviceInfo, result));
        };
        if info.is_sdm15() {
            self.send(Stage::SelfTest, &SELF_TEST, now_ms)
        } else {
            Output::Failed(StartError::WrongModel(info.model))
        }
    }

    fn self_test_reply(&mut self, frame: Frame<'_>, now_ms: u64) -> Output {
        let result = SelfTest::from_frame(frame);
        let Ok(test) = result else {
            return Output::Failed(classify(Stage::SelfTest, result));
        };
        if test.passed() {
            self.send(Stage::SetFrequency, &SET_FREQUENCY_1000_HZ, now_ms)
        } else {
            Output::Failed(StartError::SelfTestFailed {
                result: test.result,
                error_code: test.error_code,
            })
        }
    }

    /// The part echoes the frequency command (section 3.5). An echo with another code shows that
    /// the part did not take 1000 Hz.
    fn frequency_reply(&mut self, frame: Frame<'_>, now_ms: u64) -> Output {
        if frame.command != Command::SetFrequency.code() {
            Output::Failed(StartError::UnexpectedFrame(Stage::SetFrequency))
        } else if frame.payload != [OutputFrequency::Hz1000.code()] {
            Output::Failed(StartError::BadReply(Stage::SetFrequency))
        } else {
            self.send(Stage::StartScan, &START_SCAN, now_ms)
        }
    }

    fn first_scan_reply(&mut self, frame: Frame<'_>) -> Output {
        let result = ScanSample::from_frame(frame);
        let Ok(distance) = result else {
            return Output::Failed(classify(Stage::StartScan, result));
        };
        self.state = SequenceState::Scanning;
        Output::Sample(distance)
    }

    fn scanning(frame: Option<Frame<'_>>) -> Output {
        let Some(frame) = frame else {
            return Output::Wait;
        };
        if let Ok(distance) = ScanSample::from_frame(frame) {
            Output::Sample(distance)
        } else {
            Output::Wait
        }
    }
}

#[cfg(kani)]
mod proofs;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
