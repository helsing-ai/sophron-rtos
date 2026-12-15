// @relation(SPH-PORT-036, DEMO-HOST-005, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The block driver task of the host system. It owns the encrypted volume, an AES-256-XTS device
//! over the file block device of the host port, and serves it to the recorder only (SPH-PORT-036).
//!
//! The volume file and its key are fixed for the host system, as the base address of a memory card
//! controller is fixed for a board. A key in source is acceptable for a demonstration volume only.

use hs_sophron_block_device::Blocking;
use hs_sophron_demo_recorder_tasks::declarations::{StorageHandles, ids};
use hs_sophron_device_cores::fde::{EncryptedDevice, SoftwareAes256, xts_aes256};
use hs_sophron_host::{BLOCK_BYTES, FileBlockDevice};
use hs_sophron_io::block::{BlockServer, NoBuffer};
use hs_sophron_task::{Received, Start, Sys, Task, Timer};

/// The file of the host that holds the volume, in the `build` directory of the workspace. The
/// path is fixed at build time, so the test and the executable use the same file from any working
/// directory.
pub const VOLUME_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../build/recorder-volume.img"
);
/// The number of blocks of the volume: 32 MiB.
pub const VOLUME_BLOCKS: u64 = 65_536;

/// Gives the two AES-256 keys of XTS of the demonstration volume.
pub fn demonstration_key() -> [u8; 64] {
    core::array::from_fn(|index| {
        u8::try_from(index)
            .unwrap_or(0)
            .wrapping_mul(37)
            .wrapping_add(11)
    })
}

/// The encrypted volume.
pub type Volume = EncryptedDevice<FileBlockDevice, SoftwareAes256>;

/// Opens the encrypted volume at `path`.
pub fn open(path: &std::path::Path) -> Volume {
    let device = FileBlockDevice::open(path, VOLUME_BLOCKS).expect("open the volume file");
    EncryptedDevice::new(device, xts_aes256(&demonstration_key()))
}

/// Serves the encrypted volume to the recorder for ever.
pub struct Storage;

impl Task for Storage {
    type Handles = StorageHandles;

    fn run<S: Sys>(sys: &S, _start: Start, _timer: Timer<S>, _handles: StorageHandles) {
        // The file and the cipher end each operation at its start, so the task needs no interrupt and
        // no timer (SPH-PORT-051).
        let volume = Blocking::new(open(std::path::Path::new(VOLUME_PATH)));
        let mut server: BlockServer<Blocking<Volume, BLOCK_BYTES>, NoBuffer, BLOCK_BYTES, 1, 0> =
            BlockServer::new(volume, ids::BLOCK_CLIENTS_STORAGE, []);
        loop {
            if let Received::Request(request) = sys.recv(0, true) {
                server.handle(sys, &request);
            }
        }
    }
}
