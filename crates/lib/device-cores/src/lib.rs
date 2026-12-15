// @relation(SPH-LIB-DEV-001, SPH-LIB-DEV-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Portable protocol cores for devices: DroneCAN, CRSF radio control, clock alignment, sector
//! encryption, the sensors on a bus, and an Ethernet PHY on MDIO.
//!
//! Each module is behind a cargo feature of its name, and the default build has none
//! (SPH-LIB-DEV-002). A system takes only the drivers that it has.
//!
//! # Use
//!
//! Each module is pure: no bus types, no executor and no allocator. The task that owns a device moves
//! bytes or frames in and out. These modules decode and encode them. A sensor driver names only the
//! `embedded-hal` bus traits, and takes its waits from a blocking delay that the caller gives
//! (SPH-LIB-DEV-014).
//!
//! # Features
//!
//! - `all`: every module, for the tests and the documentation of this crate.
//! - `clocksync`: alignment of a local clock to a companion clock (SPH-LIB-DEV-009).
//! - `crsf`: CRSF radio-control receiver parser and telemetry builders (SPH-LIB-DEV-007,
//!   SPH-LIB-DEV-008).
//! - `dronecan`: DroneCAN transfer layer and messages (SPH-LIB-DEV-003).
//! - `dronecan_node`: the node side of DroneCAN, its broadcasts, requests and responses
//!   (SPH-LIB-DEV-086 to SPH-LIB-DEV-090). It enables `dronecan`.
//! - `fde`: AES-256-XTS sector encryption, as a wrapper block device (SPH-LIB-XTS-001).
//! - `synth`: synthesis of the DroneCAN broadcasts for bench injection (SPH-LIB-DEV-006). It enables
//!   `dronecan`. A build that flies does not enable it.
//! - `sensor`: the bring-up contract of the sensor drivers, with the waits from the caller
//!   (SPH-LIB-DEV-014).
//! - `health`: the continuous built-in test of a driver of a configured part (SPH-LIB-DEV-033).
//! - `icm45686`: the ICM-45686 IMU on an SPI device (SPH-LIB-DEV-010). It enables `sensor`.
//! - `bmm150`: the BMM150 magnetometer on an I2C bus (SPH-LIB-DEV-047). It enables `sensor`.
//! - `bmm350`: the BMM350 magnetometer on an I2C bus (SPH-LIB-DEV-012). It enables `sensor`.
//! - `icp201xx`: the ICP-201xx barometer on an SPI device (SPH-LIB-DEV-013). It enables `sensor`.
//! - `phy`: an Ethernet PHY through the Clause 22 registers on an MDIO bus, with the LAN8742A
//!   identity (SPH-LIB-DEV-015, SPH-LIB-DEV-016).
//! - `icm42688p`: the ICM-42688-P, IIM-42652 and IIM-42653 IMUs on an SPI device (SPH-LIB-DEV-018,
//!   SPH-LIB-DEV-045). It enables `sensor`.
//! - `icm42670p`: the ICM-42670-P IMU on an SPI device (SPH-LIB-DEV-019). It enables `sensor`.
//! - `icp10125`: the ICP-10125 barometer on an I2C bus (SPH-LIB-DEV-020). It enables `sensor`.
//! - `dps310`: the DPS310 barometer on an I2C bus (SPH-LIB-DEV-021). It enables `sensor`.
//! - `bmp388`: the BMP388 and BMP390 barometers on an I2C bus (SPH-LIB-DEV-046). It enables
//!   `sensor`.
//! - `ilps22qs`: the ILPS22QS barometer on an I2C bus (SPH-LIB-DEV-022). It enables `sensor`.
//! - `ak09918c`: the AK09918C magnetometer on an I2C bus (SPH-LIB-DEV-023). It enables `sensor`.
//! - `mmc5616wa`: the MMC5616WA magnetometer on an I2C bus (SPH-LIB-DEV-024). It enables `sensor`.
//! - `hmc5883l`: the HMC5883L magnetometer on an I2C bus (SPH-LIB-DEV-025). It enables `sensor`.
//! - `qmc5883l`: the QMC5883L magnetometer on an I2C bus (SPH-LIB-DEV-026). It enables `sensor`.
//! - `rm3100`: the RM3100 magnetometer on an I2C bus (SPH-LIB-DEV-077). It enables `sensor`.
//! - `ms4525do`: the MS4525DO differential pressure sensor on an I2C bus (SPH-LIB-DEV-027). It
//!   enables `sensor`.
//! - `auav`: the AUAV dual pressure sensor, both channels, on an I2C bus (SPH-LIB-DEV-070). It
//!   enables `sensor`.
//! - `sdm15`: the SDM15 single-point LIDAR on a serial link (SPH-LIB-DEV-081). It enables
//!   `sensor`.
//! - `ina2xx`: the INA226, INA228, INA237 and INA238 power monitors on an I2C bus
//!   (SPH-LIB-DEV-028). It enables `sensor`.
//! - `adxl345`: the ADXL345 accelerometer on an SPI device (SPH-LIB-DEV-029). It enables `sensor`.
//! - `mcp2518fd`: the MCP2518FD CAN FD controller on an SPI device (SPH-LIB-DEV-030).
//! - `ism330dhcx`: the ISM330DHCX IMU on an I2C bus (SPH-LIB-DEV-049). It enables `sensor`.
//! - `iis2mdc`: the IIS2MDC magnetometer on an I2C bus (SPH-LIB-DEV-050). It enables `sensor`.
//! - `lps22hh`: the LPS22HH barometer on an I2C bus (SPH-LIB-DEV-052). It enables `sensor`.
//! - `hts221`: the HTS221 humidity and temperature sensor on an I2C bus (SPH-LIB-DEV-053). It enables
//!   `sensor`.
//! - `i2c_scan`: a scan of an I2C bus for bring-up, and its comparison with the declared addresses
//!   (SPH-LIB-DEV-056, SPH-LIB-DEV-057).
//!
//! # Example
//!
//! Decode a CRSF link statistics frame from the bytes of a receiver UART, with the `crsf` feature.
//!
//! ```rust
//! # #[cfg(not(feature = "crsf"))]
//! # fn main() {}
//! # #[cfg(feature = "crsf")]
//! fn main() {
//!     use hs_sophron_device_cores::crsf::{CrsfParser, Packet};
//!
//!     // Address, length, type 0x14, ten payload bytes, CRC-8/DVB-S2.
//!     let frame = [
//!         0xC8, 12, 0x14, 40, 0, 80, 0, 0, 0, 0, 0, 0, 0, 0xB1,
//!     ];
//!     let mut parser = CrsfParser::new();
//!     let packet = parser.push_bytes(&frame);
//!     let Some(Packet::LinkStatistics(stats)) = packet else {
//!         panic!("the frame must decode");
//!     };
//!     assert_eq!(stats.uplink_link_quality, 80);
//!     assert_eq!(stats.rssi_0_254(), 203);
//! }
//! ```
//!
//! Align a local clock to a companion clock, with the `clocksync` feature.
//!
//! ```rust
//! # #[cfg(not(feature = "clocksync"))]
//! # fn main() {}
//! # #[cfg(feature = "clocksync")]
//! fn main() {
//!     use hs_sophron_device_cores::clocksync::{ClockSync, Config, Event};
//!
//!     let mut sync = ClockSync::new(Config::COMPANION);
//!     // The first companion timestamp creates the map.
//!     let event = sync.observe(5_000_000, 1_000_000);
//!     assert_eq!(event, Event::Acquired);
//!     let map = sync.snapshot();
//!     assert!(map.synced);
//!     assert_eq!(map.at(1_000_000), 5_000_000);
//! }
//! ```
//!
//! For the use of the modules in a task, see `demos/b-u585i-iot02a/src/sensors.rs`.
//!
//! # Requirements
//!
//! SPH-LIB-DEV-001, SPH-LIB-DEV-002 and, in the modules, the requirements that each module cites.

#![cfg_attr(not(test), no_std)]
#![cfg_attr(coverage_nightly, feature(coverage_attribute))]
// Tests are allowed to panic — that is how they report.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
    )
)]

#[cfg(feature = "adxl345")]
pub mod adxl345;
#[cfg(feature = "ak09918c")]
pub mod ak09918c;
#[cfg(feature = "auav")]
pub mod auav;
#[cfg(feature = "bmm150")]
pub mod bmm150;
#[cfg(feature = "bmm350")]
pub mod bmm350;
#[cfg(feature = "bmp388")]
pub mod bmp388;
#[cfg(feature = "clocksync")]
pub mod clocksync;
#[cfg(feature = "crsf")]
pub mod crsf;
#[cfg(feature = "dps310")]
pub mod dps310;
#[cfg(feature = "dronecan")]
pub mod dronecan;
#[cfg(feature = "fde")]
pub mod fde;
#[cfg(feature = "health")]
pub mod health;
#[cfg(feature = "hmc5883l")]
pub mod hmc5883l;
#[cfg(feature = "hts221")]
pub mod hts221;
#[cfg(feature = "i2c_scan")]
pub mod i2c_scan;
#[cfg(feature = "icm42670p")]
pub mod icm42670p;
#[cfg(feature = "icm42688p")]
pub mod icm42688p;
#[cfg(feature = "icm45686")]
pub mod icm45686;
#[cfg(feature = "icp10125")]
pub mod icp10125;
#[cfg(feature = "icp201xx")]
pub mod icp201xx;
#[cfg(feature = "iis2mdc")]
pub mod iis2mdc;
#[cfg(feature = "ilps22qs")]
pub mod ilps22qs;
#[cfg(feature = "ina2xx")]
pub mod ina2xx;
#[cfg(feature = "ism330dhcx")]
pub mod ism330dhcx;
#[cfg(feature = "lps22hh")]
pub mod lps22hh;
#[cfg(feature = "mcp2518fd")]
pub mod mcp2518fd;
#[cfg(feature = "mmc5616wa")]
pub mod mmc5616wa;
#[cfg(feature = "ms4525do")]
pub mod ms4525do;
#[cfg(feature = "phy")]
pub mod phy;
#[cfg(feature = "qmc5883l")]
pub mod qmc5883l;
#[cfg(feature = "rm3100")]
pub mod rm3100;
#[cfg(feature = "sdm15")]
pub mod sdm15;
#[cfg(feature = "sensor")]
pub mod sensor;

#[cfg(feature = "crsf")]
pub use crsf::CrsfParser;

// The recording bus models of the host tests (SPH-LIB-DEV-063).
#[cfg(all(test, feature = "sensor"))]
#[allow(
    dead_code,
    reason = "each driver test uses the models of its bus; a build with one feature uses one"
)]
mod test_bus;
