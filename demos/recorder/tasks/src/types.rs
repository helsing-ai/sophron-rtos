// @relation(DEMO-HOST-005, SPH-PORT-012, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The fixed-layout value that the sensor publishes in its ring.

use hs_sophron_port::plain_struct;

plain_struct! {
    /// One attitude sample: a unit quaternion in millionths, with its time and its sequence.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Attitude {
        /// The sample count since the sensor started.
        pub sequence: u32,
        /// The time of the sample in microseconds.
        pub time_us: u64,
        /// The quaternion components w, x, y and z, in millionths.
        pub quaternion: [i32; 4],
    }
}
