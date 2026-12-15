<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Block devices and storage

This page describes the crates that store data on a block device. These crates follow:

- the block device interface;
- the SD card protocol core and the SDMMC driver of the STM32H7;
- the exFAT file system, the formatter and the MCAP writer;
- the block device between tasks in `hs-sophron-io`.

The storage stack has these layers, from the medium to the application:

| Layer | Crate | Interface that it gives |
| --- | --- | --- |
| Card protocol | `hs-sophron-sd` | Commands, responses and the card initialisation as steps. |
| Card controller | `hs-sophron-stm32h7-sdmmc` | `SplitDevice<512>` |
| Driver task | `hs_sophron_io::block::BlockServer` | Requests to a block driver task. |
| Client | `hs_sophron_io::block::RemoteBlockDevice`, `BufferedBlockDevice` | `BlockDevice<SIZE>` |
| Sector encryption | `hs_sophron_device_cores::fde::EncryptedDevice` | `BlockDevice<SIZE>` |
| File system | `hs-sophron-exfat` | Files and directories. |
| Formatter | `hs-sophron-storage` | A formatted exFAT volume. |
| Recording format | `hs-sophron-mcap` | MCAP records in a caller buffer. |

Each layer above the card controller uses only the `BlockDevice` trait of the layer below. The file
system therefore runs unchanged on a memory card, an encrypted volume, a host file or a block driver
task. The sector encryption is in the crate of device protocol cores: refer to
[Device protocol cores](device-cores.md).

## `hs-sophron-block-device`

| Property | Value |
| --- | --- |
| Profile | `qm` |
| Features | none |
| Requirements | `SPH-LIB-BLK` (`docs/requirements/libraries/10-block-device.sdoc`) |

The crate defines two interfaces for a device of blocks of `SIZE` bytes.

- `BlockDevice<SIZE>` is the blocking interface (SPH-LIB-BLK-001). It has the operations `read`,
  `write` and `size`. Each operation returns when the device has completed it. The interface uses
  no `async` and no executor.
- `SplitDevice<SIZE>` is the split-phase interface (SPH-LIB-BLK-003). It has the operations
  `start_read`, `start_write`, `start_size`, `progress`, `take_read` and `take_size`. Each start
  operation and each call of `progress` return and do not wait for the device. `take_read` gives
  the block only when the last operation was a read that ended without an error. In each other
  case it sets each byte of the block of the caller to zero, so that the caller gets no block of an
  earlier operation (SPH-LIB-BLK-005).

The associated type `Align` of each interface gives the alignment of the block buffers
(SPH-LIB-BLK-002). A block is an `Aligned<Self::Align, [u8; SIZE]>`, so a device can move a block
by DMA with no copy. The functions `block_bytes` and `block_bytes_mut` give the bytes of a block
with no `unsafe` code. The crate re-exports `Aligned`, `Alignment` and the alignments `A1` to
`A16` of the `aligned` crate.

`progress` gives a `Progress<E>`:

| Variant | Meaning |
| --- | --- |
| `Idle` | No operation is started, or the end of the last operation was reported. |
| `Busy` | The operation runs. The device reports its next step by its interrupt. |
| `Wait(us)` | The operation runs. The device has no interrupt for its next step. Call `progress` again after `us` microseconds. |
| `Done(result)` | The operation ended with `result`. The device reports the end one time. |

A start that comes while an operation runs gives the error `Started`. The adapter `Blocking<D, SIZE>`
makes a `BlockDevice` into a `SplitDevice` that completes each operation in the call that starts it.

This example is the block device of the `disk` task of the QEMU demonstration, in
`demos/qemu/src/disk.rs`, in a shorter form:

```rust,ignore
use hs_sophron_block_device::{A4, Aligned, BlockDevice};

const SIZE: usize = 512;

struct RamDisk {
    blocks: [[u8; SIZE]; 8],
}

#[derive(Debug)]
struct OutOfRange;

impl BlockDevice<SIZE> for RamDisk {
    type Error = OutOfRange;
    type Align = A4;

    fn read(&mut self, address: u32, data: &mut [Aligned<A4, [u8; SIZE]>]) -> Result<(), OutOfRange> {
        for (offset, block) in data.iter_mut().enumerate() {
            let index = usize::try_from(address).map_err(|_| OutOfRange)?.saturating_add(offset);
            **block = *self.blocks.get(index).ok_or(OutOfRange)?;
        }
        Ok(())
    }

    fn write(&mut self, address: u32, data: &[Aligned<A4, [u8; SIZE]>]) -> Result<(), OutOfRange> {
        for (offset, block) in data.iter().enumerate() {
            let index = usize::try_from(address).map_err(|_| OutOfRange)?.saturating_add(offset);
            *self.blocks.get_mut(index).ok_or(OutOfRange)? = **block;
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, OutOfRange> {
        Ok(8 * SIZE as u64)
    }
}
```

## `hs-sophron-sd`

| Property | Value |
| --- | --- |
| Profile | `qm` |
| Features | none |
| Requirements | `SPH-LIB-SD` (`docs/requirements/libraries/50-sd.sdoc`) |

The crate is the protocol core of an SD memory card in SD mode with a 4-bit bus (SPH-LIB-SD-001).
It holds no register and no detail of one card controller.

- `Command` gives each command and its argument, for example `Command::go_idle()`,
  `Command::send_op_cond()`, `Command::read_block(argument)` and `Command::write_block(argument)`.
- `Init` is the card initialisation of the SD Physical Layer Simplified Specification, section 4.2
  (SPH-LIB-SD-002). `Init::start()` gives the first `Step`. `Init::answer(response)` takes the
  response to the last command and gives the next `Step`. `Init::resume()` gives the step after a
  pause.
- A `Step` is the next command, a pause of a given time, a change of the bus, or the end with the
  identified `Card`. A step needs no wait.
- `Card` holds the relative card address, the capacity class and the capacity in blocks of
  `BLOCK_BYTES`.
- `block_argument(&card, block)` gives the argument of a block read or write (SPH-LIB-SD-003). The
  argument is the block address on a high capacity card, and the byte address on a standard card. It gives
  `None` for a block at or past the capacity of the card.

The initialisation refuses a card of version 1, a card that is not ready after `MAX_READY_POLLS`
commands `ACMD41`, and a response that does not decode.

The module `spi` gives the initialisation in SPI mode, for a card on an SPI controller
(SPH-LIB-SD-004). SPI mode has no CMD2, CMD3 or CMD7, and gives the capacity class through CMD58:

- `SpiInit` is the machine of steps: CMD0, CMD8, CMD55 and ACMD41 until the card is ready, CMD58,
  CMD59 to turn the CRC check on, CMD9 for the capacity, and CMD16 on a standard capacity card.
- `SpiCommand` carries the CRC byte of each command, and names the response that the driver reads:
  R1, R3, R7 or a register in a data block.
- A `SpiStep` is the next command, a pause, the change to the data clock (`SpiStep::Fast`), or the
  end with the `Card`.
- `SpiCommand::read_block(&card, block)` and `SpiCommand::write_block(&card, block)` take the
  argument of `block_argument`.

A block moves in a data block: `START_TOKEN`, 512 bytes and their `crc16`. `DataResponse::decode`
reads the answer of the card to a written block (SPH-LIB-SD-005). CMD0 is sent again, at most
`MAX_GO_IDLE` times, while a card that a reset left in a transfer does not answer it with the idle
state.

The feature `spi-card` adds the module `spi_card`. `SpiLink` joins an `embedded-hal` `SpiBus` and an
`OutputPin` as the chip select, and runs the commands of the initialisation. `SpiCard` then serves
the identified card as a `SplitDevice<512>` (SPH-LIB-SD-006):

- The start of a read or a write returns at once. Each call of `progress` moves at most a bounded
  number of bytes, and gives `Progress::Wait` with `PAUSE_US` while the card has no data or is busy.
- A read ends with a time-out after 100 ms without a start token, and a write after 250 ms of busy.
- A read is a multiple-block read, CMD18, which stays open: a read of the next block takes the next
  data block with no command. Another operation ends the open read with CMD12 first
  (SPH-LIB-SD-007).

The users of the crate are `hs-sophron-stm32h7-sdmmc` in SD mode, and the card task of the RP2350
demonstration in SPI mode.

## Block devices between tasks: `hs_sophron_io::block`

| Property | Value |
| --- | --- |
| Profile | `qm` |
| Features | none |
| Requirements | SPH-PORT-032, SPH-PORT-036, SPH-PORT-051, SPH-PORT-052, SPH-PORT-053, SPH-PORT-057, SPH-LIB-BLK-004 |

A block driver task owns a block device and serves it to its client tasks as requests
(SPH-PORT-036). The module `hs_sophron_io::block` gives the two sides.

`BlockServer<D, B, SIZE, CLIENTS, BUFFERS>` is the driver side. `D` is a `SplitDevice<SIZE>`. The
server holds these items:

- The `BlockClient` entries of the clients, which the build tool generates from the manifest as
  `ids::BLOCK_CLIENTS_<TASK>`.
- The shared block buffers, each with its `BlockBufferGrant` from `ids::BLOCK_BUFFERS_<TASK>`.

The server has these methods:

| Method | Function |
| --- | --- |
| `new(device, clients, buffers)` | Creates the server. |
| `handle(sys, &request)` | Serves one request. It replies at once, or holds the request until its operation ends. |
| `poll(sys)` | Asks the device for the progress of the running operation, and replies when it ends. |
| `busy()` | Tells whether an operation of the device runs. |
| `wake_after()` | Gives the time in microseconds of the last `Progress::Wait` of the running operation. The task arms its timer for it. |

The server does not wait for the device (SPH-PORT-051). The task waits for the interrupt of the
device or for its timer in a receive, and then calls `poll`. The server holds at most one request of
each client. When an operation ends, it starts the request of the waiting client of the highest
priority (SPH-PORT-052).

### Ranges of the clients

The manifest gives each client a range of blocks with a `[[block_client]]` entry (SPH-BLD-029). A
client addresses its range from block zero, and `size` gives the size of the range. The server
refuses a request from a task that is not a client, with the code `CODE_NOT_CLIENT`. It refuses a
block outside the range of the client with the code `CODE_OUT_OF_RANGE`.

The server gives a client no byte that another client sent, and no byte of a block outside the range
of the client (SPH-LIB-BLK-004). The rule applies to each reply and to each shared block buffer. It
also applies to a reply with an error code, and to a request that ends before its last block.

```toml
[[block_client]]
driver = "disk"
client = "writer"
first_block = 0
blocks = 4

[[block_client]]
driver = "disk"
client = "reader"
first_block = 4
blocks = 4
```

### The two clients

`RemoteBlockDevice<'sys, S, SIZE>` is a client with no shared buffer. It implements `BlockDevice<SIZE>`
with requests to the driver task. A request carries at most `MAX_PAYLOAD` bytes, so the client moves
each block in chunks:

- A write sends the chunks of one block. The driver writes the block when the last chunk arrives.
- A read asks for each chunk. The driver reads the block for the first chunk, and keeps it for the
  others.

`BufferedBlockDevice<'sys, S, B, SIZE>` is a client with a shared block buffer (SPH-PORT-053). A
request names the buffer, a block address and a count of blocks, and carries no block data. The
driver moves the blocks between the device and the buffer. One request moves at most as many blocks
as the buffer holds.

The manifest declares a shared block buffer with a `[[block_buffer]]` entry (SPH-BLD-030). The build
tool places the buffer as a region of the client and of the driver. When the device of the driver
has a bus master, the buffer is also a DMA buffer of that master (SPH-BLD-018). The client and the
driver must be of the same band.

```toml
[[block_buffer]]
name = "writer_blocks"
driver = "disk"
client = "writer"
blocks = 2
```

A driver task whose clients have no shared buffer uses the type `NoBuffer` for `B`, and an empty
array of buffers.

The error type of both clients is `BlockError`:

| Variant | Cause |
| --- | --- |
| `NotClient` | The caller is not a client of the driver. |
| `BadRequest` | The driver refused the request as malformed, or replied with an unknown code. |
| `Device` | The device of the driver reported an error. |
| `OutOfRange` | The block address is outside the range of the client. |
| `DriverFailed` | The driver task faulted or restarted before it replied. |

This example is the serving loop of the `disk` task of the QEMU demonstration. The disk completes
each operation in the call that starts it, so the task needs no interrupt and no timer:

```rust,ignore
let mut server: BlockServer<_, DmaBuffer, SIZE, 2, 1> =
    BlockServer::new(Blocking::new(disk), ids::BLOCK_CLIENTS_DISK, buffers);
loop {
    if let Received::Request(request) = sys.recv(0, true) {
        server.handle(sys, &request);
    }
}
```

The `writer` task of the same system is the client with the shared buffer:

```rust,ignore
let mut device: BufferedBlockDevice<'_, S, _, SIZE> =
    BufferedBlockDevice::new(sys, ids::DISK, handles.peripherals.writer_blocks);
let written = device.write(1, &blocks[..]).is_ok();
```

These systems use the block device between tasks:

| System | Driver task | Device | Client |
| --- | --- | --- | --- |
| `demos/qemu` | `disk` | A disk in the memory of the task. | `writer` with a shared buffer, `reader` without. |
| `demos/recorder` | `storage` | An encrypted file of the host. | `recorder` |

## `hs-sophron-exfat`

| Property | Value |
| --- | --- |
| Profile | `qm` |
| Features | `defmt`, `log`: formatting and logging through these crates. No feature is in the default build. |
| Requirements | `SPH-LIB-EXFAT` (`docs/requirements/libraries/20-exfat.sdoc`) |

The crate is a blocking exFAT file system (SPH-LIB-EXFAT-001). `FileSystem<D, SIZE, N>` mounts a
volume on a `D: BlockDevice<SIZE>`. `N` is the number of slots of the sector cache. The file system
has these operations:

- `new`, `mount`, `into_inner`, `dev_mut` and `geometry`.
- `open(path, options)`, which gives a `File`. `OpenOptions` has the fields `read`, `write`,
  `append`, `truncate`, `create` and `create_new`.
- `exists`, `read_dir`, `remove_file`, `create_directory`, `rename`, `remove_dir` and `write`.

A `File` has the operations `read`, `write`, `seek`, `flush`, `close` and `metadata`. Each takes the
`FileSystem` as an argument.

The crate does not reference the allocator, and its implementation source holds no panic site
(SPH-LIB-EXFAT-002). A corrupt, hostile, full or fragmented medium gives an `ExFatError`, not a panic
(SPH-LIB-EXFAT-005). The recipe `just storage-guard` shows both properties.

## `hs-sophron-storage`

| Property | Value |
| --- | --- |
| Profile | `qm` |
| Features | none |
| Requirements | SPH-LIB-EXFAT-003, SPH-LIB-EXFAT-004, SPH-LIB-EXFAT-006, SPH-LIB-EXFAT-007 |

The crate partitions and formats a block device as an exFAT volume that `hs-sophron-exfat` mounts.

- `format::format(dev, volume_sectors, volume_serial, label)` formats a
  `BlockDevice<SECTOR, Align = A4>`, with `SECTOR` equal to 512. It gives the `Layout` of the volume.
- `format::plan(volume_sectors)` gives the `Layout` with no write, or `TooSmall`.
- `partition::locate(sector0, card_sectors)` reads sector 0 and gives a `Volume`: `Whole`,
  `Partition { lba, sectors }` or `Unrecognised` (SPH-LIB-EXFAT-004, SPH-LIB-EXFAT-006).
- `partition::declare_filesystem(sector0, lba, fs_type)` writes the type of the file system into
  the partition entry (SPH-LIB-EXFAT-007). The type of exFAT is `EXFAT_PARTITION_TYPE`.

The formatter writes the boot region last. A format that stops before its end therefore leaves a
medium that does not mount.

## `hs-sophron-mcap`

| Property | Value |
| --- | --- |
| Profile | `qm` |
| Features | none |
| Requirements | `SPH-LIB-MCAP` (`docs/requirements/libraries/30-mcap.sdoc`) |

The crate writes MCAP records into a buffer that the caller supplies (SPH-LIB-MCAP-001). It does not
allocate, and it does not access a storage device. `Writer::new(buffer)` creates a writer. The
writer has these record methods: `magic`, `header`, `schema`, `channel`, `message`, `metadata`,
`data_end`, `footer` and `finish`. The methods `written`, `remaining` and `reset` give and empty the
buffer. `channel` takes a `Channel`, and `message` and `message_prefix` take a `MessageHeader`: each
struct holds the fixed fields of its record.

Each record method is atomic. A record that does not fit gives `Overflow`, and leaves the buffer and
its position unchanged (SPH-LIB-MCAP-002). `metadata` writes a named set of key and value pairs,
for the provenance of a session (SPH-LIB-MCAP-003). The writer writes an unchunked data section with
no index.

This example is the start of a recording in the recorder demonstration,
`demos/recorder/tasks/src/tasks.rs`:

```rust,ignore
let mut buffer = [0u8; 4096];
let mut writer = Writer::new(&mut buffer);
writer.magic()?;
writer.header("sophron", "sophron/demo-recorder")?;
writer.metadata("provenance", |map| map.entry("software", "hs-sophron-demo-recorder"))?;
writer.schema(1, "Attitude", "jsonschema", ATTITUDE_SCHEMA)?;
writer.channel(ATTITUDE_CHANNEL, |_| Ok(()))?;
let header = MessageHeader { channel_id: 1, sequence, log_time_ns: time_ns, publish_time_ns: time_ns };
writer.message(header, payload)?;
file.write(&mut volume, writer.written())?;
writer.reset();
```

## Related pages

- [Libraries overview](overview.md)
- [Device protocol cores](device-cores.md), for the sector encryption.
- [The STM32H7 SDMMC driver](../drivers/sdmmc.md)
- [USB](usb.md), for the USB mass storage class.
- [The recorder demonstration](../explanation/recorder.md)
- [Demonstrations](../demos/demos.md)
