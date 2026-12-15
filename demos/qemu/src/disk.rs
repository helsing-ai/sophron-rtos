// @relation(SPH-PORT-036, SPH-PORT-052, SPH-PORT-053, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `disk` of the QEMU demonstration system: it owns a RAM disk of 8 blocks in its data area,
//! and serves it to its block clients, each on its own range (SPH-PORT-036). It moves the blocks of
//! the writer through the block buffer that the two tasks share (SPH-PORT-053).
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
    include!(concat!(env!("OUT_DIR"), "/start_disk.rs"));

    use hs_sophron_block_device::{A4, Aligned, BlockDevice, Blocking};
    use hs_sophron_io::block::BlockServer;
    use hs_sophron_task::{BlockBufferGrant, Received, Start, Sys, Task, Timer};
    use hs_sophron_task_rt::DmaBuffer;

    /// The size of a block.
    const SIZE: usize = 512;
    /// The number of blocks of the disk.
    const BLOCKS: usize = 8;

    /// A disk in the memory of the task.
    struct RamDisk {
        blocks: [[u8; SIZE]; BLOCKS],
    }

    /// A block outside the disk.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct OutOfRange;

    impl BlockDevice<SIZE> for RamDisk {
        type Error = OutOfRange;
        type Align = A4;

        fn read(
            &mut self,
            address: u32,
            data: &mut [Aligned<A4, [u8; SIZE]>],
        ) -> Result<(), OutOfRange> {
            for (offset, block) in data.iter_mut().enumerate() {
                let index = usize::try_from(address)
                    .map_err(|_| OutOfRange)?
                    .saturating_add(offset);
                **block = *self.blocks.get(index).ok_or(OutOfRange)?;
            }
            Ok(())
        }

        fn write(
            &mut self,
            address: u32,
            data: &[Aligned<A4, [u8; SIZE]>],
        ) -> Result<(), OutOfRange> {
            for (offset, block) in data.iter().enumerate() {
                let index = usize::try_from(address)
                    .map_err(|_| OutOfRange)?
                    .saturating_add(offset);
                *self.blocks.get_mut(index).ok_or(OutOfRange)? = **block;
            }
            Ok(())
        }

        fn size(&mut self) -> Result<u64, OutOfRange> {
            Ok(u64::try_from(BLOCKS.saturating_mul(SIZE)).unwrap_or(0))
        }
    }

    /// The disk lives in the data area of the task, not on its stack.
    static mut DISK: RamDisk = RamDisk {
        blocks: [[0; SIZE]; BLOCKS],
    };

    pub struct Disk;

    impl Task for Disk {
        type Handles = hs_sophron_task_rt::TaskHandles<DiskHandles, DiskPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            start: Start,
            timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<DiskHandles, DiskPeripherals>,
        ) {
            run_disk(sys, start, timer, handles)
        }
    }

    /// The body of [`Disk`].
    fn run_disk<S: Sys>(
        sys: &S,
        _start: Start,
        _timer: Timer<S>,
        handles: hs_sophron_task_rt::TaskHandles<DiskHandles, DiskPeripherals>,
    ) {
        // SAFETY: the task takes the one reference to the disk here, and keeps it for ever.
        #[allow(unsafe_code, static_mut_refs)]
        let disk = unsafe { &mut DISK };
        let [grant]: [BlockBufferGrant; 1] = ids::BLOCK_BUFFERS_DISK;
        let buffers: [(BlockBufferGrant, DmaBuffer); 1] =
            [(grant, handles.peripherals.writer_blocks)];
        // The disk ends each operation at its start, so the task needs no interrupt and no timer
        // (SPH-PORT-051).
        let mut server: BlockServer<_, DmaBuffer, SIZE, 2, 1> =
            BlockServer::new(Blocking::new(disk), ids::BLOCK_CLIENTS_DISK, buffers);
        // HA-ALLOW(HA-BOUNDED-LOOP): a driver task serves for as long as the system runs.
        loop {
            if let Received::Request(request) = sys.recv(0, true) {
                server.handle(sys, &request);
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
