<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Device protocol cores

This page describes the crate of device protocol cores, `hs-sophron-device-cores`.

A protocol core decodes and encodes the protocol of a device. It holds no register of a chip. A
task that owns a device uses a [peripheral driver](../drivers/overview.md) for the bus and a
protocol core for the device.

## `hs-sophron-device-cores`

| Property | Value |
| --- | --- |
| Profile | `qm` |
| Requirements | `SPH-LIB-DEV` (`docs/requirements/libraries/60-device-cores.sdoc`), `SPH-LIB-XTS` (`docs/requirements/libraries/40-xts.sdoc`) |

Each module is pure (SPH-LIB-DEV-001). It has no bus type, no executor, no allocator and no `async`.
The task that owns the device moves the bytes or the frames. A function that needs a time takes it
as a parameter.

Each module is behind a cargo feature of its name (SPH-LIB-DEV-002). The default build holds no
module and no third-party dependency. Each module builds with only its own feature. The recipe
`just driver-features` shows these properties.

| Feature | Module | Function | Needs | Requirements |
| --- | --- | --- | --- | --- |
| `dronecan` | `dronecan` | The DroneCAN (UAVCAN v0) transfer layer and messages. | none | SPH-LIB-DEV-003, SPH-LIB-DEV-004, SPH-LIB-DEV-005 |
| `dronecan_node` | `dronecan::node` | The node side of DroneCAN: its broadcasts, the requests that it serves and its responses. | `dronecan` | SPH-LIB-DEV-086, SPH-LIB-DEV-087, SPH-LIB-DEV-088, SPH-LIB-DEV-089, SPH-LIB-DEV-090 |
| `synth` | `dronecan::synth` | Synthesis and corruption of DroneCAN broadcasts, for the bench. | `dronecan` | SPH-LIB-DEV-006 |
| `crsf` | `crsf` | The CRSF receiver decode and the telemetry frames. | none | SPH-LIB-DEV-007, SPH-LIB-DEV-008 |
| `clocksync` | `clocksync` | The alignment of a remote clock to the local clock. | none | SPH-LIB-DEV-009 |
| `fde` | `fde` | AES-256-XTS sector encryption and the encrypting block device. | the `aes` and `zeroize` crates, `hs-sophron-block-device` | SPH-LIB-XTS-001, SPH-LIB-XTS-002, SPH-LIB-XTS-003 |
| `health` | `health` | The continuous built-in test of a driver of a configured part. | none | SPH-LIB-DEV-033 |
| `sensor` | `sensor` | The bring-up contract of a sensor driver, and the sample type of each kind of sensor. | `embedded-hal`, `health` | SPH-LIB-DEV-014, SPH-LIB-DEV-039 |
| `icm45686` | `icm45686` | The ICM-45686 IMU on an SPI device. | `sensor` | SPH-LIB-DEV-010, SPH-LIB-DEV-011 |
| `bmm350` | `bmm350` | The BMM350 magnetometer on an I2C bus. | `sensor` | SPH-LIB-DEV-012 |
| `bmm150` | `bmm150` | The BMM150 magnetometer on an I2C bus, with the factory compensation from its trim registers. | `sensor` | SPH-LIB-DEV-047 |
| `phy` | `phy` | An Ethernet PHY through the Clause 22 registers on an MDIO bus. It checks the identity against the parts that the caller accepts, and gives the identities of the LAN8742A and the KSZ8091. | none | SPH-LIB-DEV-015, SPH-LIB-DEV-016, SPH-LIB-DEV-017 |
| `icp201xx` | `icp201xx` | The ICP-201xx barometer on an SPI device. | `sensor` | SPH-LIB-DEV-013 |
| `icp10125` | `icp10125` | The ICP-10125 barometer on an I2C bus, with the factory calibration from its one-time programmable memory. | `sensor` | SPH-LIB-DEV-020 |
| `dps310` | `dps310` | The DPS310 barometer on an I2C bus, with the calibration coefficients of the part. | `sensor` | SPH-LIB-DEV-021 |
| `bmp388` | `bmp388` | The BMP388 and BMP390 barometers on an I2C bus, with the factory trimming coefficients of the part. | `sensor` | SPH-LIB-DEV-046 |
| `hmc5883l` | `hmc5883l` | The HMC5883L magnetometer on an I2C bus. | `sensor` | SPH-LIB-DEV-025 |
| `qmc5883l` | `qmc5883l` | The QMC5883L magnetometer on an I2C bus. | `sensor` | SPH-LIB-DEV-026 |
| `ina2xx` | `ina2xx` | The INA226, INA228, INA237 and INA238 power monitors on an I2C bus, calibrated for the shunt and the current range that the caller gives. | `sensor` | SPH-LIB-DEV-028 |
| `icm42688p` | `icm42688p` | The ICM-42688-P, IIM-42652 and IIM-42653 IMUs on an SPI device, with the FIFO and a packet integrity check. The driver identifies the part by WHO_AM_I. | `sensor` | SPH-LIB-DEV-018, SPH-LIB-DEV-045 |
| `icm42670p` | `icm42670p` | The ICM-42670-P IMU on an SPI device, with its FIFO and a packet integrity check. | `sensor` | SPH-LIB-DEV-019 |
| `ilps22qs` | `ilps22qs` | The ILPS22QS barometer on an I2C bus. | `sensor` | SPH-LIB-DEV-022 |
| `ak09918c` | `ak09918c` | The AK09918C magnetometer on an I2C bus. | `sensor` | SPH-LIB-DEV-023 |
| `mmc5616wa` | `mmc5616wa` | The MMC5616WA magnetometer on an I2C bus, with the automatic SET and RESET of the part and its self-test. | `sensor` | SPH-LIB-DEV-024 |
| `rm3100` | `rm3100` | The RM3100 magnetometer on an I2C bus, in continuous mode, with its built-in self test. | `sensor` | SPH-LIB-DEV-077 to SPH-LIB-DEV-080 |
| `ms4525do` | `ms4525do` | The MS4525DO differential pressure sensor on an I2C bus. A stale sample and a fault reach the caller. | `sensor` | SPH-LIB-DEV-027 |
| `auav` | `auav` | The AUAV dual pressure sensor on an I2C bus: the differential channel and the absolute channel, with the factory compensation of each channel. | `sensor` | SPH-LIB-DEV-070 to SPH-LIB-DEV-076 |
| `sdm15` | `sdm15` | The SDM15 single-point LIDAR on a serial link: the frame decoder, the frames of the commands, and the start sequence of the part. | `sensor` | SPH-LIB-DEV-081 to SPH-LIB-DEV-085 |
| `adxl345` | `adxl345` | The ADXL345 accelerometer on an SPI device. | `sensor` | SPH-LIB-DEV-029 |
| `mcp2518fd` | `mcp2518fd` | The MCP2518FD CAN FD controller on an SPI device: bit timing, classic and CAN FD frames, and the error state. | `embedded-hal`, `health` | SPH-LIB-DEV-030 |
| `all` | each module | Each module, for the tests and the documentation of the crate. | each feature | none |

A build for flight does not enable `synth`.

### DroneCAN

The module `dronecan` parses the 29-bit identifier and the tail byte of a classic CAN frame:
`MessageId::parse` and `ServiceId::parse`. `Reassembler::ingest` and `Reassembler::ingest_service`
take one frame and give a complete `Transfer` when its last frame arrives. The reassembler holds
transfers from more than one source at the same time. It checks the transfer CRC that the data-type
signature seeds, with `transfer_crc`. A frame of one transfer does not change another transfer.

`encode_transfer` and `encode_service_transfer` split a payload into frames. The module encodes the
node status heartbeat (`encode_node_status`), the ESC raw command (`encode_esc_raw_command`), the
arming status and the parameter requests (SPH-LIB-DEV-004). The module `dronecan::messages` decodes
the range measurement, the raw air data, the magnetic field and the GNSS fix broadcasts
(SPH-LIB-DEV-005): `decode_range`, `decode_raw_air_data`, `decode_magnetic_field` and
`decode_gnss_fix2`. `GnssFix2::utc_time_us` gives the absolute time only when the time standard of
the fix converts to UTC exactly.

With the `dronecan_node` feature, the module `dronecan::node` gives the node side of DroneCAN:

- `NodeStatus::encode` gives the node status with its vendor code. `encode_raw_air_data`,
  `encode_magnetic_field` and `encode_range` give the broadcasts of a sensor node
  (SPH-LIB-DEV-086).
- `decode_getset_request`, `decode_restart_request` and `decode_begin_firmware_update` decode the
  requests that a node serves. A malformed request gives `None` (SPH-LIB-DEV-087).
- `encode_node_info`, `encode_getset_response`, `encode_restart_response` and
  `encode_begin_firmware_update_response` give the responses (SPH-LIB-DEV-088).
  `GetSetResponse::UNKNOWN` tells the client that the node holds no such parameter.
  `NODE_INFO_RESPONSE_MAX`, `GETSET_RESPONSE_MAX` and `BEGIN_FIRMWARE_UPDATE_RESPONSE_MAX` give the
  largest payload of each response, and `MAX_NODE_PAYLOAD` the largest of them.
- `NodeReceiver::ingest` gives a `ServiceRequest` only for a request to the node, of a service that
  the node serves, with a correct transfer CRC. `ServiceRequest::response_id` addresses the
  response to the sender (SPH-LIB-DEV-089). The receiver reassembles each request up to
  `NODE_REQUEST_MAX` bytes, the largest request that the DSDL permits, in `NODE_REQUEST_SLOTS`
  slots. This takes about 1 KiB of RAM. `Reassembler::with_capacity` gives a reassembler of other
  sizes.
- `TransferIdCounter::take` gives the transfer ID of each broadcast of one data type
  (SPH-LIB-DEV-090).

A node task answers a request:

```rust,ignore
use hs_sophron_device_cores::dronecan::{encode_service_transfer, node};

let mut receiver = node::NodeReceiver::new(node_id);
if let Some(request) = receiver.ingest(id, data, |service| match service {
    node::GET_NODE_INFO_ID => Some(node::GET_NODE_INFO_SIGNATURE),
    _ => None,
}) {
    let length = node::encode_node_info(&info, &mut payload).ok_or(Error::Encode)?;
    let count = encode_service_transfer(
        request.response_id(node_id),
        request.transfer_id,
        node::GET_NODE_INFO_SIGNATURE,
        &payload[..length],
        &mut frames,
    );
}
```

With either `synth` or `dronecan_node`, the module `dronecan::broadcast` encodes the range, raw air
data and magnetic field broadcasts. `dronecan::node` and `dronecan::synth` both give these encoders,
so the bench injects the bytes that a node sends.

With the `synth` feature, the module `dronecan::synth` encodes each broadcast that the crate decodes.
`apply_fault` corrupts a transfer with a `Fault`: a wrong CRC, a missing frame, a wrong toggle bit or
a missing last frame (SPH-LIB-DEV-006).

### CRSF

`CrsfParser` decodes a CRSF byte stream. `push(byte)` and `push_bytes(bytes)` give a `Packet` when a
complete frame with a correct CRC arrives (SPH-LIB-DEV-007):

- `Packet::RcChannels` holds the 16 radio channels as pulse widths in microseconds.
- `Packet::LinkStatistics` holds a `LinkStats`. `LinkStats::rssi_0_254` gives the signal strength
  on a scale of 0 to 254.

The functions `gps`, `vario`, `battery`, `baro_altitude`, `attitude` and `flight_mode` build the
telemetry frames as a `TelemFrame` (SPH-LIB-DEV-008). They take physical units, and scale and
saturate each value. `gps` takes the fix as a `GpsFix`.

A radio task uses the parser:

```rust,ignore
use hs_sophron_device_cores::crsf::{CrsfParser, Packet};

let mut parser = CrsfParser::new();
if let Some(Packet::RcChannels(channels)) = parser.push_bytes(&bytes) {
    // channels[0] is channel 1, in microseconds.
}
```

### Clock alignment

`ClockSync` estimates the offset and the rate between the local clock and a remote clock
(SPH-LIB-DEV-009). `ClockSync::new(Config::COMPANION)` and `ClockSync::new(Config::INERTIAL)` give
the two configurations of the crate. `observe(remote_us, local_us)` takes one timestamp of the
remote clock and the local time of its arrival, and gives an `Event`. `snapshot()` gives a
`Snapshot`, and `Snapshot::at(local_us)` maps a local time to the remote clock.

The estimate rejects an observation that is further than the two clocks can drift. It corrects by a
slew, so a mapped time does not go backwards. It steps only at the first acquisition and at a
confirmed discontinuity. `healthy()` tells whether the clocks are aligned.

### Sector encryption

With the `fde` feature, the module `fde` encrypts and decrypts a sector with AES-256-XTS under a
512-bit key (SPH-LIB-XTS-001). The sector number is the tweak.

- `BlockCipher256` is the interface of the block cipher, so a hardware cipher can replace the
  software cipher `SoftwareAes256`.
- `Xts256<C>` has the operations `encrypt_sector` and `decrypt_sector`.
- `xts_aes256(&key)` makes an `Xts256<SoftwareAes256>` from a 64-byte key.
- `EncryptedDevice<D, C>` wraps a `BlockDevice` (SPH-LIB-XTS-002). It encrypts each block on write
  and decrypts it on read, with the block address as the sector number.

The crate does not store the key. `xts_aes256` overwrites the copies of the key halves that it makes,
and the AES backend overwrites its key schedule when it is dropped, through the `zeroize` crate
(SPH-LIB-XTS-003). The compiler does not remove these writes. Without the feature, the crate does not
depend on a cipher.

The `storage` task of the recorder demonstration, `demos/recorder/src/storage.rs`, serves an
encrypted file of the host:

```rust,ignore
use hs_sophron_device_cores::fde::{EncryptedDevice, xts_aes256};

let device = FileBlockDevice::open(path, VOLUME_BLOCKS)?;
let volume = EncryptedDevice::new(device, xts_aes256(&key));
```

### Sensor drivers

The trait `sensor::Sensor` is the bring-up contract of a sensor driver (SPH-LIB-DEV-014):

- `probe()` reads the identity register of the device and gives its raw value.
- `configure(&mut delay)` applies the operating configuration. It takes each wait from a blocking
  `embedded-hal` `DelayNs` that the caller gives.

The read of a sample is a method of each driver, because the sampling models of the devices differ.
A sensor driver gives its sample in the shared type of its kind from `sensor`, and gives `None` when
the part has no new sample. It
implements `health::Health`, which reads the configuration of the part back and writes nothing. The
owning task calls `health` as its continuous built-in test, and treats a sensor that gives `None`
for longer than its period allows as a fault.

| Driver | Bus | Read | Identity |
| --- | --- | --- | --- |
| `icm45686::Icm45686<SPI>` | `SpiDevice` | `configure_fifo`, `read_fifo`, then `parse_fifo_packet`, which gives an `Imu` in each packet and refuses the invalid code and a saturated axis | `WHO_AM_I_VALUE` |
| `bmm350::Bmm350<I2C>` | `I2c` | `read` gives `Option<Magnetometer>`, with the factory compensation from the one-time programmable memory, and refuses a saturated channel. `self_test` runs the self-test of the part. `with_data_ready` puts data-ready on the INT pin | `CHIP_ID_VALUE` |
| `bmm150::Bmm150<I2C>` | `I2c` | `read` gives `Option<Magnetometer>`, with the factory compensation from the trim registers, and refuses an overflow. `self_test` runs the normal self-test | `CHIP_ID_VALUE` |
| `icp201xx::Icp201xx<SPI>` | `SpiDevice` | `read_fifo` gives `Option<Barometer>`, the mean of the packets in the FIFO, and refuses a saturated channel | `DEVICE_ID_VALUE` |
| `icp10125::Icp10125<I2C>` | `I2c` | `read(&mut delay)` gives a `Barometer`. It starts a measurement in the mode of `set_mode` and waits for it, so each sample is new | `PRODUCT_ID` |
| `dps310::Dps310<I2C>` | `I2c` | `read_sample` gives `Option<Barometer>` | `PRODUCT_ID` |
| `bmp388::Bmp388<I2C>` | `I2c` | `read_sample` gives `Option<Barometer>`. `part` gives the part that `configure` found | `CHIP_ID_BMP388` or `CHIP_ID_BMP390` |
| `hmc5883l::Hmc5883l<I2C>` | `I2c` | `read` gives `Option<Magnetometer>`, and refuses a saturated axis. `self_test` runs the positive self-test of the part | `CHIP_ID_VALUE` |
| `qmc5883l::Qmc5883l<I2C>` | `I2c` | `read` gives `Option<Magnetometer>`, and refuses a saturated axis | `CHIP_ID_VALUE` |
| `ina2xx::Ina2xx<I2C>` | `I2c` | `read` gives `Option<Power>`, all from one conversion. The `Calibration` gives the power, the shunt voltage and the die temperature | The model byte of the `Part` |
| `icm42688p::Icm42688p<SPI>` | `SpiDevice` | `configure_fifo`, `read_fifo`, then `parse_fifo_packet` with the `Part` of `part()`, which gives an `Imu` in each packet with the full scale of the part | The WHO_AM_I value of each accepted `Part` |
| `icm42670p::Icm42670p<SPI>` | `SpiDevice` | `configure_fifo`, `read_fifo`, then `parse_fifo_packet`, which gives an `Imu` in each packet | `WHO_AM_I_VALUE` |
| `ilps22qs::Ilps22qs<I2C>` | `I2c` | `read_sample` gives `Option<Barometer>` | `WHO_AM_I_VALUE` |
| `ak09918c::Ak09918c<I2C>` | `I2c` | `read` gives `Option<Magnetometer>`, and refuses a magnetic overflow and a saturated axis. `self_test` runs the self-test of the part | `DEVICE_ID_VALUE` |
| `mmc5616wa::Mmc5616wa<I2C>` | `I2c` | `read` gives `Option<Magnetometer>`, and refuses a saturated axis. `self_test` runs the self-test of the part | `CHIP_ID_VALUE` |
| `rm3100::Rm3100<I2C>` | `I2c` | `read` gives `Option<Magnetometer>`, and refuses a saturated axis. `self_test` runs the built-in self test of the part and configures the part again | The layout of HSHAKE; `probe` gives REVID, which has no documented value |
| `ms4525do::Ms4525do<I2C>` | `I2c` | `read_sample` gives `Option<DifferentialPressure>`: `None` for a stale sample, and an error for a fault | The status bits of one read |
| `auav::Auav<I2C>` | `I2c` | One driver for each channel. `start`, then `read_status` or the EOC pin, then `read_sample`, which gives `Option<Sample>`: `None` while the part is busy, and an error for a fault status. `measure` does the three steps. A `Sample` holds a `DifferentialPressure` or a `Barometer` | None: the status byte of one read |
| `adxl345::Adxl345<SPI>` | `SpiDevice` | `read_sample` gives `Option<Accelerometer>`, and refuses a saturated axis. `self_test` runs the self-test of the part. `with_data_ready` puts DATA_READY on INT1 or INT2 | `DEVICE_ID_VALUE` |

The SDM15 LIDAR is on a serial link and has no register, so `sdm15` gives no `Sensor` driver. The
task that owns the UART gives each byte to `sdm15::Decoder::push`, and each frame that it gives to
`sdm15::StartSequence::update` with the time of the call. The sequence gives each command to send,
checks the model and the self-test of the part, and then gives each scan frame as a `ScanSample`.
`ScanSample::distance` gives a `Distance` in metres, and refuses a distance outside 50 mm to
15000 mm.

`Icm45686::configure_fifo` sets the FIFO watermark as a number of packets (SPH-LIB-DEV-011). With a
watermark, INT1 reports a FIFO count at or above the watermark.

A driver at support level 0 has host tests on a model of its bus, and has not run on the device. The
[support matrix](../support-matrix.md) gives the level of each driver.

`mcp2518fd::Mcp2518fd<SPI>` is a controller, not a sensor, so it does not implement `Sensor`. It
takes the nominal and the data bit timing from the caller, and gives its own `Frame` and `Id` types,
because `embedded-can` has no CAN FD frame. The SPI clock of the caller must not be more than
17 MHz (errata DS80000789, item 4).

The MCP2518FD driver follows the data sheet, the errata and the Linux `mcp251xfd` driver:

- `Config::clock_hz` gives the oscillator frequency. The driver uses it to set the transmitter delay
  compensation above 1 Mbit/s.
- `Config::filter` selects the frames that the receive FIFO accepts: `Filter::All`,
  `Filter::Standard` or `Filter::Extended`.
- Each register and RAM access has a CRC (SPH-LIB-DEV-043). A read with a bad CRC is read again
  one time, then gives `Error::ReadCrc`. A write that the part refuses gives `Error::WriteCrc`.
- The RAM error correction is on (SPH-LIB-DEV-044). `Health::health` and `check_ram` give
  `Error::Ram` for a single-bit or a double-bit error. The flags stay set until the owning task
  calls `clear_ram_errors`, because `health` writes nothing.
- `check_identity` identifies the part from the reset values of OSC and C1CON, and gives the
  `DeviceId` that DEVID reports. The data sheet gives no DEVID value for the MCP2518FD, so the
  driver refuses no ID.

`ina2xx::Calibration::new(part, shunt_ohm, max_current_a)` computes the current LSB and the value of
the calibration register before the driver touches the bus. It refuses a shunt resistance or a
current that is not positive and finite, and a calibration that the register cannot hold.

In a Sophron task, `hs_sophron_safe_io::delay::TimerDelay` gives the `DelayNs` from the timer of the task.
A task that owns a sensor builds a `TimerDelay` from its timer and passes it to the configure
function of the driver:

```rust,ignore
let mut delay = TimerDelay::new(timer);
let ready = sensor.configure(&mut delay).is_ok();
```

## Related pages

- [Libraries overview](overview.md)
- [Block devices and storage](storage.md)
- [Peripheral drivers](../drivers/overview.md)
- [Demonstrations](../demos/demos.md)
