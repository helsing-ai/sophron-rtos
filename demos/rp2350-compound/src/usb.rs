// @relation(DEMO-RP2350-008, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `usb` of the compound demonstration, on core 0 (DEMO-RP2350-008): it owns the USB controller
//! and presents one compound device to the host, with a mass storage function and a serial port
//! (CDC-ACM). The mass storage function reads and writes the blocks of the card through the card
//! task, as in the demonstration of the USB drive. The serial port moves bytes only: the bytes of
//! the host go into the `host_in` ring for the shell on core 1, and the text records of the
//! `core1_out` ring and the chunks of the `log_out` ring go to the host. The task parses nothing.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile demonstration task")]

#[cfg(target_os = "none")]
#[path = "chunk.rs"]
mod chunk;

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

    use super::chunk::{CHUNK_BYTES, pack, unpack};
    use embedded_io::Write;
    use hs_sophron_block_device::{A4, Aligned, BlockDevice};
    use hs_sophron_cell::{RingRead, RingReader, RingWriter};
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_io::block::BufferedBlockDevice;
    use hs_sophron_rp2350_usb::{Config, Rp2350Bus};
    use hs_sophron_task::{Start, Sys, Task, Timer};
    use hs_sophron_task_rt::{DmaBuffer, Region};
    use hs_sophron_usbd_msc::{BLOCK, BlockRequest, MscClass};
    use usb_device::bus::UsbBusAllocator;
    use usb_device::class::UsbClass;
    use usb_device::device::{StringDescriptors, UsbDevice, UsbDeviceBuilder, UsbVidPid};
    use usbd_serial::SerialPort;

    /// The test product 0x0003 of the vendor 0x1209 of pid.codes. It is not unique: no device
    /// outside a test bench uses it (DEMO-RP2350-008).
    const VID_PID: UsbVidPid = UsbVidPid(0x1209, 0x0003);
    /// DOORBELL_OUT_SET at the start of the window of the doorbell registers, and the bit of core 1
    /// that tells the shell that the host sent bytes.
    const DOORBELL_OUT_SET: u32 = 0x00;
    const HOST_BELL: u32 = 1;

    type Bus = Rp2350Bus<Region>;
    type Card<'sys, S> = BufferedBlockDevice<'sys, S, DmaBuffer, BLOCK>;
    type Block = Aligned<A4, [u8; BLOCK]>;
    type Text = RingReader<'static, [u32; 4], 4, 32>;
    type Output = RingReader<'static, [u32; 5], 5, 32>;
    /// The kind of a record of the output ring of the shell that holds a chunk of text.
    const KIND_TEXT: u32 = 1;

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
    }

    /// The serial side of the task: the rings to and from core 1, the doorbell of core 1, and a
    /// chunk of text that the host did not take yet.
    struct Serial {
        host_in: RingWriter<'static, [u32; 4], 4, 16>,
        shell_out: Output,
        log_out: Text,
        bell: Region,
        pending: Option<([u8; CHUNK_BYTES], usize)>,
    }

    /// Moves the bytes of the host into the `host_in` ring, and rings core 1 when it moved any.
    fn take_host_bytes(serial: &mut Serial, port: &mut SerialPort<'_, Bus>) {
        let mut bytes = [0u8; CHUNK_BYTES];
        let mut moved = false;
        for _ in 0..4 {
            let Ok(count) = port.read(&mut bytes) else {
                break;
            };
            let (words, _) = pack(bytes.get(..count).unwrap_or(&[]));
            serial.host_in.push(&words);
            moved = true;
        }
        if moved {
            serial.bell.write(DOORBELL_OUT_SET, HOST_BELL);
        }
    }

    /// Writes the text of core 1 to the host: the chunk that the host did not take, then the shell
    /// text before the log text, a bounded number of chunks for each call.
    fn give_text(serial: &mut Serial, port: &mut SerialPort<'_, Bus>) {
        for _ in 0..8 {
            let chunk = serial.pending.take().or_else(|| {
                next_text(&mut serial.shell_out).or_else(|| next_chunk(&mut serial.log_out))
            });
            let Some((bytes, count)) = chunk else {
                return;
            };
            let written = port.write(bytes.get(..count).unwrap_or(&[])).unwrap_or(0);
            if written < count {
                serial.pending = Some(rest_of(&bytes, written, count));
                return;
            }
        }
    }

    /// Gives the bytes of a chunk from `written` to `count`, as a chunk of their own.
    fn rest_of(
        bytes: &[u8; CHUNK_BYTES],
        written: usize,
        count: usize,
    ) -> ([u8; CHUNK_BYTES], usize) {
        let mut rest = [0u8; CHUNK_BYTES];
        let left = bytes.get(written..count).unwrap_or(&[]);
        for (slot, byte) in rest.iter_mut().zip(left.iter()) {
            *slot = *byte;
        }
        (rest, left.len())
    }

    /// Gives the next chunk of text of the output ring of the shell, or `None`. A command record in
    /// the ring is for the server, and is passed over.
    fn next_text(ring: &mut Output) -> Option<([u8; CHUNK_BYTES], usize)> {
        for _ in 0..8 {
            let RingRead::Value([kind, count, a, b, c]) = ring.read() else {
                return None;
            };
            if kind != KIND_TEXT {
                continue;
            }
            let chunk = unpack(&[count, a, b, c]);
            if chunk.1 > 0 {
                return Some(chunk);
            }
        }
        None
    }

    /// Gives the next chunk of a text ring that holds bytes, or `None`.
    fn next_chunk(ring: &mut Text) -> Option<([u8; CHUNK_BYTES], usize)> {
        for _ in 0..4 {
            let RingRead::Value(words) = ring.read() else {
                return None;
            };
            let chunk = unpack(&words);
            if chunk.1 > 0 {
                return Some(chunk);
            }
        }
        None
    }

    /// Answers each block request of the mass storage class from the card task.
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
                ahead.first = None;
                let [data] = &mut block;
                **data = *msc.block();
                let wrote = card.write(address, &block).is_ok();
                msc.write_done(wrote);
            }
        }
    }

    /// The polls without an event after which the task waits for the next event.
    const IDLE_POLLS: u32 = 256;
    /// The polls between two reads of the time.
    const POLLS_PER_CLOCK: u32 = 64;
    /// The longest time of one activation, well inside the budget of the task.
    const ACTIVATION_US: u64 = 20_000;
    /// The longest time between two reads of the log text of core 0: the period of the logfmt task.
    const TEXT_PERIOD_US: u64 = 100_000;

    /// The card task behind the mass storage function, and the blocks that the last read fetched.
    struct Storage<'sys, S: Sys> {
        card: Card<'sys, S>,
        ahead: ReadAhead,
    }

    /// Polls the stack and both functions after an event, while packets flow.
    fn poll<S: Sys>(
        sys: &S,
        device: &mut UsbDevice<'_, Bus>,
        functions: (&mut MscClass<'_, Bus>, &mut SerialPort<'_, Bus>),
        storage: &mut Storage<'_, S>,
        serial: &mut Serial,
    ) {
        let (msc, port) = functions;
        let start = sys.now_us();
        let mut idle = 0u32;
        let mut polls = 0u32;
        // HA-ALLOW(HA-BOUNDED-LOOP): IDLE_POLLS polls without an event, or ACTIVATION_US in all,
        // end the loop.
        while idle < IDLE_POLLS {
            let classes: &mut [&mut dyn UsbClass<Bus>] = &mut [msc, port];
            let active = device.poll(classes);
            serve_blocks(&mut storage.card, &mut storage.ahead, msc);
            take_host_bytes(serial, port);
            give_text(serial, port);
            idle = if active { 0 } else { idle.saturating_add(1) };
            polls = polls.wrapping_add(1);
            let clock = polls.is_multiple_of(POLLS_PER_CLOCK);
            if clock && sys.now_us().saturating_sub(start) >= ACTIVATION_US {
                return;
            }
        }
    }

    /// Builds the compound device with the strings of the demonstration, or gives `None`.
    fn build_device(allocator: &UsbBusAllocator<Bus>) -> Option<UsbDevice<'_, Bus>> {
        let strings = StringDescriptors::default()
            .manufacturer("Helsing")
            .product("Sophron RP2350 compound")
            .serial_number("SOPHRON-0003");
        let builder = UsbDeviceBuilder::new(allocator, VID_PID)
            .strings(&[strings])
            .ok()?;
        let builder = builder.composite_with_iads().max_packet_size_0(64).ok()?;
        builder.build().ok()
    }

    pub struct Usb;

    impl Task for Usb {
        type Handles = hs_sophron_task_rt::TaskHandles<UsbHandles, UsbPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            mut timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<UsbHandles, UsbPeripherals>,
        ) {
            let mut console = RemoteWriter::new(sys, ids::CONSOLE);
            let peripherals = handles.peripherals;
            let cells = handles.cells;
            let mut card: Card<'_, S> =
                BufferedBlockDevice::new(sys, ids::CARD, peripherals.usb_blocks);
            let Ok(bytes) = card.size() else {
                let _ = console.write_all(b"usb: the card task gives no card\n");
                return;
            };
            let blocks = u32::try_from(bytes / BLOCK as u64).unwrap_or(u32::MAX);
            let mut storage = Storage {
                card,
                ahead: ReadAhead {
                    blocks: [Aligned([0; BLOCK]); AHEAD],
                    first: None,
                    capacity: blocks,
                },
            };
            let mut serial = Serial {
                host_in: cells.host_in_writer,
                shell_out: cells.core1_out_reader,
                log_out: cells.log_out_reader,
                bell: peripherals.bell_to_core1,
                pending: None,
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
            let Ok(mut port) = SerialPort::new(&allocator) else {
                return;
            };
            let Some(mut device) = build_device(&allocator) else {
                return;
            };
            let _ = console.write_all(b"usb: compound device ready\n");
            let events = ids::IRQ_14_BIT | ids::IRQ_64_BIT | timer.bit();
            // HA-ALLOW(HA-BOUNDED-LOOP): a driver task serves for as long as the system runs.
            loop {
                sys.unmask_irq(ids::IRQ_14);
                sys.unmask_irq(ids::IRQ_64);
                // The log text of core 0, with the replies of the server, rings no doorbell, so the
                // task also wakes on its timer to give that text while the host sends nothing.
                timer.arm(sys.now_us().saturating_add(TEXT_PERIOD_US));
                let _ = sys.recv(events, false);
                poll(
                    sys,
                    &mut device,
                    (&mut msc, &mut port),
                    &mut storage,
                    &mut serial,
                );
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
