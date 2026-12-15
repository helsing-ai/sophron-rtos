// @relation(SPH-PORT-036, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `reader` of the QEMU demonstration system: a block client of the disk task with no shared
//! buffer, on blocks 4 to 7 of the disk. It writes and reads back two blocks in chunks, and
//! reports the result on the console (SPH-PORT-036).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile demonstration task")]

/// The image; it exists for the target only.
#[cfg(target_os = "none")]
mod image {
    #[allow(
        dead_code,
        reason = "the declarations of the whole system; each task uses part"
    )]
    mod declarations {
        include!(concat!(env!("OUT_DIR"), "/declarations.rs"));
    }
    use declarations::*;
    include!(concat!(env!("OUT_DIR"), "/start_reader.rs"));

    use embedded_io::Write;
    use hs_sophron_block_device::{Aligned, BlockDevice};
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_io::block::RemoteBlockDevice;
    use hs_sophron_task::{Start, Sys, Task, Timer};

    const SIZE: usize = 512;

    pub struct Reader;

    impl Task for Reader {
        type Handles = hs_sophron_task_rt::TaskHandles<ReaderHandles, ReaderPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            _timer: Timer<S>,
            _handles: hs_sophron_task_rt::TaskHandles<ReaderHandles, ReaderPeripherals>,
        ) {
            let mut console = RemoteWriter::new(sys, ids::CONSOLE);
            let mut device: RemoteBlockDevice<'_, S, SIZE> = RemoteBlockDevice::new(sys, ids::DISK);
            let blocks = [Aligned([0xA5u8; SIZE]), Aligned([0x5Au8; SIZE])];
            let written = device.write(0, &blocks).is_ok();
            let mut read = [Aligned([0u8; SIZE]); 2];
            let read_ok = device.read(0, &mut read).is_ok();
            let same = *read[0] == *blocks[0] && *read[1] == *blocks[1];
            let size = device.size().unwrap_or(0);
            if written && read_ok && same && size == 4 * 512 {
                let _ = console.write_all(b"reader: 2 blocks in chunks on its own range\n");
            } else {
                let _ = console.write_all(b"reader: FAILED\n");
            }
            // HA-ALLOW(HA-BOUNDED-LOOP): the task has nothing more to do.
            loop {
                sys.recv(0, false);
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
