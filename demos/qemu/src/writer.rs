// @relation(SPH-PORT-053, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `writer` of the QEMU demonstration system: a block client of the disk task with a shared
//! block buffer. It writes three blocks, more than the buffer holds, from block 1 of its range, reads
//! them back, and reports the result on the console (SPH-PORT-053).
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
    include!(concat!(env!("OUT_DIR"), "/start_writer.rs"));

    use embedded_io::Write;
    use hs_sophron_block_device::{A4, Aligned, BlockDevice};
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_io::block::BufferedBlockDevice;
    use hs_sophron_task::{Start, Sys, Task, Timer};

    const SIZE: usize = 512;

    /// The blocks that the task writes and reads, in its data area, not on its stack.
    static mut BLOCKS: [Aligned<A4, [u8; SIZE]>; 3] = [Aligned([0; SIZE]); 3];

    /// The bytes of block `block`.
    fn pattern(block: usize) -> [u8; SIZE] {
        let seed = u8::try_from(block % 256).unwrap_or(0).wrapping_add(1);
        let mut bytes = [0u8; SIZE];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = seed
                .wrapping_mul(31)
                .wrapping_add(u8::try_from(index % 251).unwrap_or(0));
        }
        bytes
    }

    pub struct Writer;

    impl Task for Writer {
        type Handles = hs_sophron_task_rt::TaskHandles<WriterHandles, WriterPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            _timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<WriterHandles, WriterPeripherals>,
        ) {
            let mut console = RemoteWriter::new(sys, ids::CONSOLE);
            let mut device: BufferedBlockDevice<'_, S, _, SIZE> =
                BufferedBlockDevice::new(sys, ids::DISK, handles.peripherals.writer_blocks);
            // SAFETY: the task takes the one reference to its blocks here.
            #[allow(unsafe_code, static_mut_refs)]
            let blocks = unsafe { &mut BLOCKS };
            for (index, block) in blocks.iter_mut().enumerate() {
                **block = pattern(index);
            }
            let written = device.write(1, &blocks[..]).is_ok();
            for block in blocks.iter_mut() {
                **block = [0; SIZE];
            }
            let read_ok = device.read(1, &mut blocks[..]).is_ok();
            let mut same = true;
            for (index, block) in blocks.iter().enumerate() {
                same &= **block == pattern(index);
            }
            let refused = device.read(4, &mut blocks[..1]).is_err();
            if written && read_ok && same && refused {
                let _ = console
                    .write_all(b"writer: 3 blocks through the shared buffer, range enforced\n");
            } else {
                let _ = console.write_all(b"writer: FAILED\n");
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
