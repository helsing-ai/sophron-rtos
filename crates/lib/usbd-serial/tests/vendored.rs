// @relation(SPH-DRV-USB-001, scope=file, role=Verifies)
//! Tests of the changes to the vendored class crate: the line coding conversions keep the upstream
//! values without `unsafe` code.

use usbd_serial::{ParityType, StopBits};

/// @relation(SPH-DRV-USB-001, scope=function, role=Verifies)
#[test]
fn each_stop_bits_value_converts_as_upstream() {
    let cases = [
        (0, StopBits::One),
        (1, StopBits::OnePointFive),
        (2, StopBits::Two),
        (3, StopBits::One),
        (255, StopBits::One),
    ];
    for (value, expected) in cases {
        let found = StopBits::from(value);
        let same = match found {
            StopBits::One | StopBits::OnePointFive | StopBits::Two => found == expected,
        };
        assert!(same, "stop bits value {value}");
    }
}

/// @relation(SPH-DRV-USB-001, scope=function, role=Verifies)
#[test]
fn each_parity_value_converts_as_upstream() {
    let cases = [
        (0, ParityType::None),
        (1, ParityType::Odd),
        (2, ParityType::Even),
        (3, ParityType::Mark),
        (4, ParityType::Space),
        (5, ParityType::None),
    ];
    for (value, expected) in cases {
        let found = ParityType::from(value);
        let same = match found {
            ParityType::None
            | ParityType::Odd
            | ParityType::Even
            | ParityType::Mark
            | ParityType::Space => found == expected,
        };
        assert!(same, "parity value {value}");
    }
}

/// The class crate depends on no `embedded-hal` 0.2 crate and on no `nb` crate (SPH-DRV-USB-001).
/// @relation(SPH-DRV-USB-001, scope=function, role=Verifies)
#[test]
fn the_class_crate_depends_on_no_embedded_hal_0_2_and_no_nb() {
    let manifest = include_str!("../Cargo.toml");
    let dependencies = manifest
        .split("[dependencies]")
        .nth(1)
        .and_then(|rest| rest.split("\n[").next())
        .unwrap_or_default();
    for line in dependencies.lines() {
        let name = line.split('=').next().unwrap_or_default().trim();
        assert_ne!(name, "nb", "{line}");
        assert_ne!(name, "embedded-hal", "{line}");
    }
    assert!(
        dependencies.contains("usb-device"),
        "the class is for usb-device"
    );
}
