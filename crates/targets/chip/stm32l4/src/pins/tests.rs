// @relation(SPH-CHIP-L4-023, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// The package has PA0 to PA15, PB0 to PB15, PC13 to PC15, PH0, PH1 and PH3, and no other pin
/// (DS11453, table 15).
/// @relation(SPH-CHIP-L4-023, scope=function, role=Verifies)
#[test]
fn the_package_has_only_its_pins() {
    for number in 0..16 {
        assert!(on_package(GPIOA, number));
        assert!(on_package(GPIOB, number));
    }
    let port_c: Vec<u32> = (0..16).filter(|&n| on_package(GPIOC, n)).collect();
    assert_eq!(port_c, [13, 14, 15]);
    let port_h: Vec<u32> = (0..16).filter(|&n| on_package(GPIOH, n)).collect();
    assert_eq!(port_h, [0, 1, 3]);
    assert!(!on_package(3, 0), "no port D on the package");
    assert!(!on_package(GPIOA, 16));
    assert!(!on_package(8, 0), "no port I");
}

/// A port with no pin on the package is not a port of the board.
/// @relation(SPH-CHIP-L4-023, scope=function, role=Verifies)
#[test]
fn only_the_ports_of_the_package_have_names() {
    assert_eq!(port_of("gpioa"), Some(GPIOA));
    assert_eq!(port_of("gpiob"), Some(GPIOB));
    assert_eq!(port_of("gpioc"), Some(GPIOC));
    assert_eq!(port_of("gpioh"), Some(GPIOH));
    assert_eq!(port_of("gpiod"), None);
    assert_eq!(port_of("gpioi"), None);
    assert_eq!(port_of("usart1"), None);
}

/// A pin of the board needs a pin of the package, a function of 0 to 15 and a known output stage
/// (SPH-CHIP-L4-023).
/// @relation(SPH-CHIP-L4-023, scope=function, role=Verifies)
#[test]
fn a_board_pin_needs_a_pin_of_the_package() {
    let pin = board_pin("gpiob", 6, 4, "open-drain");
    assert_eq!(
        pin,
        Some(BoardPin {
            pin: Pin {
                port: GPIOB,
                number: 6
            },
            function: AlternateFunction::AF4,
            output: OutputType::OpenDrain,
        })
    );
    assert_eq!(
        board_pin("gpioc", 0, 0, "push-pull"),
        None,
        "PC0 is not on the package"
    );
    assert_eq!(board_pin("gpioa", 9, 16, "push-pull"), None);
    assert_eq!(board_pin("gpioa", 9, 7, "weak"), None);
}
