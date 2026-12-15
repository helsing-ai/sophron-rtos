// @relation(DEMO-RP2350-005, BOARD-PIZERO-005, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `usb` of the RP2350 demonstration (DEMO-RP2350-005): it owns the USB controller and presents
//! the TF card to the host as a USB mass storage device. The card task owns the card; this task is
//! its block client, and reads and writes each block that the mass storage class asks for through
//! requests (SPH-PORT-032, SPH-PORT-036). The blocks move through the buffer that the two tasks
//! share (SPH-PORT-053). A read fetches the blocks after the one asked for, because a host reads a
//! run of blocks. The task does not own SPI1.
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
    include!(concat!(env!("OUT_DIR"), "/start_usb.rs"));

    use embedded_io::Write;
    use hs_sophron_block_device::{A4, Aligned, BlockDevice};
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_io::block::BufferedBlockDevice;
    use hs_sophron_rp2350_usb::{Config, Rp2350Bus};
    use hs_sophron_task::{Start, Sys, Task, Timer};
    use hs_sophron_task_rt::{DmaBuffer, Region};
    use hs_sophron_usbd_msc::{BLOCK, BlockRequest, MscClass};
    use usb_device::bus::UsbBusAllocator;
    use usb_device::device::{StringDescriptors, UsbDevice, UsbDeviceBuilder, UsbVidPid};

    /// The test product 0x0002 of the vendor 0x1209 of pid.codes. It is not unique: no device
    /// outside a test bench uses it (DEMO-RP2350-005).
    const VID_PID: UsbVidPid = UsbVidPid(0x1209, 0x0002);

    type Bus = Rp2350Bus<Region>;
    type Card<'sys, S> = BufferedBlockDevice<'sys, S, DmaBuffer, BLOCK>;
    type Block = Aligned<A4, [u8; BLOCK]>;

    /// The blocks that one read fetches: the blocks of the shared buffer.
    const AHEAD: usize = 8;

    /// The blocks that the last read fetched, from block `first`, and the size of the card.
    struct ReadAhead {
        blocks: [Block; AHEAD],
        first: Option<u32>,
        capacity: u32,
    }

    impl ReadAhead {
        /// Gives block `address`, from the blocks that the last read fetched, or after a read of
        /// the blocks from `address` to the end of the read-ahead or of the card.
        fn read<S: Sys>(&mut self, card: &mut Card<'_, S>, address: u32) -> Option<&Block> {
            let held = self.first.and_then(|first| address.checked_sub(first));
            let index = held.and_then(|offset| usize::try_from(offset).ok());
            if let Some(index) = index.filter(|index| *index < AHEAD) {
                return self.blocks.get(index);
            }
            let left = usize::try_from(self.capacity.saturating_sub(address)).unwrap_or(AHEAD);
            let count = left.clamp(1, AHEAD);
            self.first = None;
            card.read(address, self.blocks.get_mut(..count)?).ok()?;
            self.first = Some(address);
            self.blocks.first()
        }

        /// Forgets the blocks that a write changes.
        fn forget(&mut self) {
            self.first = None;
        }
    }

    /// Answers each block request of the class from the card task, until the class asks for no
    /// more.
    fn serve_blocks<S: Sys>(
        card: &mut Card<'_, S>,
        ahead: &mut ReadAhead,
        msc: &mut MscClass<'_, Bus>,
    ) {
        let mut block = [Aligned::<A4, [u8; BLOCK]>([0; BLOCK])];
        // HA-ALLOW(HA-BOUNDED-LOOP): each pass answers one request; the class asks for one block of
        // a command at a time, and stops when it waits for the host.
        while let Some(request) = msc.request() {
            if let BlockRequest::Read(address) = request {
                let data = ahead.read(card, address).map(|block| &**block);
                msc.read_done(data);
                continue;
            }
            if let BlockRequest::Write(address) = request {
                ahead.forget();
                let [data] = &mut block;
                **data = *msc.block();
                let wrote = card.write(address, &block).is_ok();
                msc.write_done(wrote);
            }
        }
    }

    pub struct Usb;

    impl Task for Usb {
        type Handles = hs_sophron_task_rt::TaskHandles<UsbHandles, UsbPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            _timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<UsbHandles, UsbPeripherals>,
        ) {
            let mut console = RemoteWriter::new(sys, ids::CONSOLE);
            let peripherals = handles.peripherals;
            let mut card: Card<'_, S> =
                BufferedBlockDevice::new(sys, ids::CARD, peripherals.usb_blocks);
            let Ok(bytes) = card.size() else {
                let _ = console.write_all(b"usb: the card task gives no card\n");
                return;
            };
            let blocks = u32::try_from(bytes / BLOCK as u64).unwrap_or(u32::MAX);
            let mut ahead = ReadAhead {
                blocks: [Aligned([0; BLOCK]); AHEAD],
                first: None,
                capacity: blocks,
            };
            let config = Config {
                vbus_detect: peripherals.usbctrl_vbus_detect,
            };
            let allocator = UsbBusAllocator::new(Rp2350Bus::new(peripherals.usbctrl, config));
            let Ok(mut msc) =
                MscClass::new(&allocator, 64, blocks, *b"HELSING ", *b"SOPHRON SD CARD ")
            else {
                return;
            };
            let strings = StringDescriptors::default()
                .manufacturer("Helsing")
                .product("Sophron RP2350 card")
                .serial_number("SOPHRON-0002");
            let Ok(builder) = UsbDeviceBuilder::new(&allocator, VID_PID).strings(&[strings]) else {
                return;
            };
            let Ok(builder) = builder.max_packet_size_0(64) else {
                return;
            };
            let Ok(mut device) = builder.build() else {
                return;
            };
            let _ = console.write_all(b"usb: mass storage ready\n");
            sys.unmask_irq(ids::IRQ_14);
            // HA-ALLOW(HA-BOUNDED-LOOP): a driver task serves for as long as the system runs.
            loop {
                let _ = sys.recv(ids::IRQ_14_BIT, false);
                poll(sys, &mut device, &mut msc, &mut card, &mut ahead);
                sys.unmask_irq(ids::IRQ_14);
            }
        }
    }

    /// The polls without an event after which the task waits for the next interrupt: longer than
    /// one packet of 64 bytes on a full-speed bus.
    const IDLE_POLLS: u32 = 256;
    /// The polls between two reads of the time. A read of the time is a system call, so the loop
    /// reads it rarely.
    const POLLS_PER_CLOCK: u32 = 64;
    /// The longest time of one activation, well inside the budget of 50 ms of the task: the task
    /// then waits for the next interrupt, which the controller raises at once while packets wait.
    const ACTIVATION_US: u64 = 20_000;

    /// Polls the stack after an interrupt of the controller, and answers the block requests that
    /// the packets gave. While packets flow, the task polls the controller again at once, so that a
    /// transfer of many packets does not wait for an interrupt and a wake of the task for each one.
    fn poll<S: Sys>(
        sys: &S,
        device: &mut UsbDevice<'_, Bus>,
        msc: &mut MscClass<'_, Bus>,
        card: &mut Card<'_, S>,
        ahead: &mut ReadAhead,
    ) {
        let start = sys.now_us();
        let mut idle = 0u32;
        let mut polls = 0u32;
        // HA-ALLOW(HA-BOUNDED-LOOP): IDLE_POLLS polls without an event, or ACTIVATION_US in all,
        // end the loop.
        while idle < IDLE_POLLS {
            let active = device.poll(&mut [msc]);
            serve_blocks(card, ahead, msc);
            idle = if active { 0 } else { idle.saturating_add(1) };
            polls = polls.wrapping_add(1);
            let clock = polls.is_multiple_of(POLLS_PER_CLOCK);
            if clock && sys.now_us().saturating_sub(start) >= ACTIVATION_US {
                return;
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
