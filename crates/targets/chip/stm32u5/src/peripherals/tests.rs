// @relation(SPH-PORT-026, SPH-PORT-027, SPH-PORT-070, SPH-CHIP-U5-009, SPH-CHIP-U5-013, SPH-CHIP-U5-015, SPH-CHIP-U5-016, SPH-CHIP-U5-017, SPH-CHIP-U5-018, SPH-CHIP-U5-026, SPH-BLD-016, SPH-BLD-026, SPH-BLD-027, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "test code panics to report a failure"
)]
use super::*;
use crate::pins::board_pin;

/// A pin of a board declaration.
fn at(port: &str, number: u32, function: u32, output: &str) -> BoardPin {
    board_pin(port, number, function, output).expect("a pin of the chip")
}

/// USART1 with the pins of the B-U585I-IOT02A.
fn usart1() -> TaskPeripheral {
    let peripheral = task_peripheral("usart1").expect("supported");
    let pins = vec![
        at("gpioa", 9, 7, "push-pull"),
        at("gpioa", 10, 7, "push-pull"),
    ];
    with_pins(peripheral, Vec::leak(pins)).expect("PA9 and PA10 carry USART1")
}

/// USART1 takes TX PA9 and RX PA10 on AF7, and no other pin (SPH-CHIP-U5-018).
/// @relation(SPH-CHIP-U5-018, SPH-CHIP-U5-013, SPH-PORT-070, scope=function, role=Verifies)
#[test]
fn usart1_accepts_only_pa9_and_pa10_on_af7() {
    let usart = usart1();
    assert_eq!(usart.pins.len(), 2);
    let peripheral = task_peripheral("usart1").expect("supported");
    let refused: [Vec<BoardPin>; 4] = [
        vec![at("gpioa", 9, 7, "push-pull")],
        vec![
            at("gpioa", 9, 1, "push-pull"),
            at("gpioa", 10, 7, "push-pull"),
        ],
        vec![
            at("gpiob", 6, 7, "push-pull"),
            at("gpiob", 7, 7, "push-pull"),
        ],
        vec![
            at("gpioa", 9, 7, "push-pull"),
            at("gpioa", 9, 7, "push-pull"),
        ],
    ];
    for pins in refused {
        assert_eq!(
            with_pins(peripheral, Vec::leak(pins.clone())),
            None,
            "{pins:?}"
        );
    }
}

/// The clock of USART1 is USART1EN of RCC_APB2ENR, with the clock of GPIOA for its pins; its reset
/// is USART1RST alone, and not the reset of GPIOA (SPH-CHIP-U5-016).
/// @relation(SPH-PORT-027, SPH-CHIP-U5-016, scope=function, role=Verifies)
#[test]
fn usart1_enables_its_own_clock_and_resets_only_itself() {
    let usart = usart1();
    let enables = clock_enables(&[usart]);
    assert_eq!(
        enables,
        ClockEnables {
            ahb2: 1,
            apb1: 0,
            apb2: 1 << 14
        }
    );
    assert_eq!(
        reset_bits(&usart),
        ClockEnables {
            ahb2: 0,
            apb1: 0,
            apb2: 1 << 14
        }
    );
}

/// I2C2 with the pins of the B-U585I-IOT02A.
fn i2c2() -> TaskPeripheral {
    let peripheral = task_peripheral("i2c2").expect("supported");
    let pins = vec![
        at("gpioh", 4, 4, "open-drain"),
        at("gpioh", 5, 4, "open-drain"),
    ];
    with_pins(peripheral, Vec::leak(pins)).expect("PH4 and PH5 carry I2C2")
}

/// I2C2 takes SCL on PB10, PF1 or PH4 and SDA on PB11, PF0 or PH5, each on AF4 with an open-drain
/// output, and no other pin (SPH-CHIP-U5-026).
/// @relation(SPH-CHIP-U5-026, SPH-CHIP-U5-013, SPH-PORT-070, scope=function, role=Verifies)
#[test]
fn i2c2_accepts_only_its_pins_on_af4_with_an_open_drain_output() {
    let peripheral = task_peripheral("i2c2").expect("supported");
    for (scl, sda) in [
        (("gpiob", 10), ("gpiob", 11)),
        (("gpiof", 1), ("gpiof", 0)),
        (("gpioh", 4), ("gpioh", 5)),
        (("gpiob", 10), ("gpioh", 5)),
    ] {
        let pins = vec![
            at(scl.0, scl.1, 4, "open-drain"),
            at(sda.0, sda.1, 4, "open-drain"),
        ];
        assert!(
            with_pins(peripheral, Vec::leak(pins)).is_some(),
            "SCL {scl:?}, SDA {sda:?}"
        );
    }
    let refused: [Vec<BoardPin>; 5] = [
        vec![at("gpioh", 4, 4, "open-drain")],
        vec![
            at("gpioh", 4, 4, "push-pull"),
            at("gpioh", 5, 4, "open-drain"),
        ],
        vec![
            at("gpioh", 4, 5, "open-drain"),
            at("gpioh", 5, 4, "open-drain"),
        ],
        vec![
            at("gpioh", 5, 4, "open-drain"),
            at("gpioh", 4, 4, "open-drain"),
            at("gpioh", 4, 4, "open-drain"),
        ],
        vec![
            at("gpiob", 6, 4, "open-drain"),
            at("gpiob", 7, 4, "open-drain"),
        ],
    ];
    for pins in refused {
        assert!(
            with_pins(peripheral, Vec::leak(pins.clone())).is_none(),
            "{pins:?}"
        );
    }
}

/// The clock of I2C2 is I2C2EN of RCC_APB1ENR1, with the clock of GPIOH for its pins; its reset is
/// I2C2RST of RCC_APB1RSTR1 alone (RM0456, sections 11.8.25 and 11.8.33; SPH-CHIP-U5-016).
/// @relation(SPH-CHIP-U5-026, SPH-PORT-027, SPH-CHIP-U5-016, scope=function, role=Verifies)
#[test]
fn i2c2_enables_its_own_clock_and_resets_only_itself() {
    let i2c = i2c2();
    assert_eq!(
        clock_enables(&[i2c]),
        ClockEnables {
            ahb2: 1 << 7,
            apb1: 1 << 22,
            apb2: 0
        }
    );
    assert_eq!(
        reset_bits(&i2c),
        ClockEnables {
            ahb2: 0,
            apb1: 1 << 22,
            apb2: 0
        }
    );
}

/// I2C2SEC and I2C2PRIV are bit 14 of GTZC1_TZSC_SECCFGR1 and PRIVCFGR1 (RM0456, sections 5.6.2
/// and 5.6.5), so a task that owns I2C2 makes that bit unprivileged and no other.
/// @relation(SPH-CHIP-U5-026, SPH-CHIP-U5-009, scope=function, role=Verifies)
#[test]
fn i2c2_is_unprivileged_only_in_its_own_tzsc_bit() {
    let privilege = tzsc_privilege(&[i2c2()]);
    assert_eq!(privilege.gtzc1[0], SECURABLE.gtzc1[0] & !(1 << 14));
    assert_eq!(privilege.gtzc1[1], SECURABLE.gtzc1[1]);
    assert_eq!(privilege.gtzc1[2], SECURABLE.gtzc1[2]);
    assert_eq!(privilege.gtzc2, SECURABLE.gtzc2);
}

/// A GPIO port enables its own clock bit of RCC_AHB2ENR1, and resets nothing: a restart puts back
/// the pins that its owner holds (SPH-CHIP-U5-016).
/// @relation(SPH-PORT-027, SPH-CHIP-U5-016, scope=function, role=Verifies)
#[test]
fn a_gpio_port_enables_its_clock_and_is_restored_not_reset() {
    for (index, name) in [
        "gpiob", "gpioc", "gpiod", "gpioe", "gpiof", "gpiog", "gpioh", "gpioi",
    ]
    .iter()
    .enumerate()
    {
        let port = task_peripheral(name).expect("a port");
        assert_eq!(port.clock.ahb2, 1 << (index + 1), "{name}");
        assert_eq!(port.reset, NO_CLOCK, "{name}");
        assert_eq!(
            port.gpio,
            Some(u8::try_from(index + 1).expect("a port index"))
        );
        assert_eq!(port.tzsc, NO_TZSC, "a GPIO port is not securable");
    }
    assert_eq!(task_peripheral("gpioa"), None, "GPIOA holds the SWD pins");
    assert_eq!(task_peripheral("gpioj"), None, "no port J");
}

/// The IWDG has no clock and no reset bit, and its TZSC bit is IWDGSEC (SPH-CHIP-U5-017).
/// @relation(SPH-CHIP-U5-017, scope=function, role=Verifies)
#[test]
fn the_iwdg_is_a_task_peripheral_with_no_clock() {
    let iwdg = task_peripheral("iwdg").expect("supported");
    assert_eq!(iwdg.clock, NO_CLOCK);
    assert_eq!(iwdg.reset, NO_CLOCK);
    assert_eq!(iwdg.tzsc.gtzc1, [1 << 7, 0, 0]);
}

/// Each securable peripheral is privileged except the peripherals of the tasks, which are
/// unprivileged (SPH-CHIP-U5-009).
/// @relation(SPH-CHIP-U5-009, scope=function, role=Verifies)
#[test]
fn only_the_peripherals_of_the_tasks_are_unprivileged() {
    assert_eq!(tzsc_privilege(&[]), SECURABLE);
    let usart = usart1();
    let iwdg = task_peripheral("iwdg").expect("supported");
    let gpioe = task_peripheral("gpioe").expect("supported");
    let privilege = tzsc_privilege(&[usart, iwdg, gpioe]);
    assert_eq!(privilege.gtzc1[0], SECURABLE.gtzc1[0] & !(1 << 7), "IWDG");
    assert_eq!(privilege.gtzc1[1], SECURABLE.gtzc1[1] & !(1 << 3), "USART1");
    assert_eq!(privilege.gtzc1[2], SECURABLE.gtzc1[2]);
    assert_eq!(privilege.gtzc2, SECURABLE.gtzc2);
}

/// The securable bits are the peripherals of the STM32U575 and the STM32U585 in RM0456, table 4, and
/// no reserved bit and no peripheral of another line.
/// @relation(SPH-CHIP-U5-009, scope=function, role=Verifies)
#[test]
fn the_securable_bits_are_the_peripherals_of_the_line() {
    let [first, second, third] = SECURABLE.gtzc1;
    assert_eq!(
        first,
        (1 << 20) - 1,
        "TIM2 to UCPD1; bit 20 reserved, 21 to 23 STM32U59x"
    );
    assert_eq!(
        second,
        (1 << 9) - 1,
        "TIM1 to SAI2; LTDC, USB, DSI and GFXTIM absent"
    );
    assert_eq!(
        third,
        (1 << 23) - 1,
        "MDF1 to RAMCFG; GPU2D and later absent"
    );
    assert_eq!(
        SECURABLE.gtzc2,
        ((1 << 13) - 1) & !(1 << 10),
        "SPI3 to ADF1, bit 10 reserved"
    );
    assert_eq!(second & (1 << 3), 1 << 3, "USART1SEC");
    assert_eq!(first & (1 << 7), 1 << 7, "IWDGSEC");
}

/// GPIOA is not in a peripheral area; GPIOB to GPIOI, USART1, I2C2 and the IWDG are, at their Secure
/// aliases (RM0456, table 6).
/// @relation(SPH-CHIP-U5-017, SPH-CHIP-U5-026, scope=function, role=Verifies)
#[test]
fn the_peripheral_areas_hold_the_ports_usart1_i2c2_and_the_iwdg() {
    let [ports, usart, i2c, iwdg] = TASK_PERIPHERAL_AREAS;
    assert_eq!(
        (ports.base, ports.base + ports.size),
        (0x5202_0400, 0x5202_2400)
    );
    assert_eq!((usart.base, usart.size), (0x5001_3800, 0x400));
    assert_eq!((i2c.base, i2c.size), (0x5000_5800, 0x400));
    assert_eq!((iwdg.base, iwdg.size), (0x5000_3000, 0x400));
}

/// The pins of I2C2 are the pins of a peripheral on their port, so an interrupt line on them stops
/// the build, and they count against a task of a lower band that owns GPIOH (SPH-BLD-016,
/// SPH-BLD-027).
/// @relation(SPH-CHIP-U5-026, SPH-BLD-016, SPH-BLD-027, scope=function, role=Verifies)
#[test]
fn the_pins_of_i2c2_are_peripheral_pins_of_gpioh() {
    let peripherals = [i2c2()];
    assert!(is_peripheral_pin(&peripherals, "gpioh", 4));
    assert!(is_peripheral_pin(&peripherals, "gpioh", 5));
    assert!(!is_peripheral_pin(&peripherals, "gpioh", 6));
    assert_eq!(port_pins(&peripherals, &[true], "gpioh"), 1 << 4 | 1 << 5);
}

/// The pins of USART1 are the pins of a peripheral, on GPIOA only, so a chip select or an interrupt
/// line on them stops the build, and no port of a task holds them (SPH-BLD-016, SPH-BLD-026).
/// @relation(SPH-BLD-016, SPH-BLD-026, SPH-BLD-027, scope=function, role=Verifies)
#[test]
fn the_pins_of_usart1_are_peripheral_pins_of_gpioa() {
    let peripherals = [usart1()];
    assert!(is_peripheral_pin(&peripherals, "gpioa", 9));
    assert!(is_peripheral_pin(&peripherals, "gpioa", 10));
    assert!(!is_peripheral_pin(&peripherals, "gpioa", 11));
    assert!(!is_peripheral_pin(&peripherals, "gpioc", 9));
    assert!(!is_peripheral_pin(&peripherals, "gpioa", 64));
    assert_eq!(port_pins(&peripherals, &[true], "gpioa"), 1 << 9 | 1 << 10);
    assert_eq!(port_pins(&peripherals, &[false], "gpioa"), 0);
    assert_eq!(port_pins(&peripherals, &[true], "gpioe"), 0);
}

/// The chip layer states that it isolates only whole ports (SPH-CHIP-U5-015).
/// @relation(SPH-CHIP-U5-015, SPH-BLD-027, scope=function, role=Verifies)
#[test]
fn the_chip_layer_isolates_only_whole_ports() {
    const { assert!(!ISOLATES_EACH_PIN) };
}

/// Each port has 16 pins; a name that is not a port of the chip has none.
/// @relation(SPH-BLD-026, scope=function, role=Verifies)
#[test]
fn each_port_has_16_pins() {
    assert_eq!(pin_count("gpioa"), 16);
    assert_eq!(pin_count("gpioi"), 16);
    assert_eq!(pin_count("gpioj"), 0);
    assert_eq!(pin_count("usart1"), 0);
}

/// The chip layer supports no USB, card or network peripheral for a task, so a board that states
/// the sensing, a switch or a link stops the build.
/// @relation(SPH-PORT-026, scope=function, role=Verifies)
#[test]
fn no_usb_card_or_network_statement_is_accepted() {
    let usart = usart1();
    assert_eq!(with_vbus_detect(usart, None), Some(usart));
    assert_eq!(with_vbus_detect(usart, Some(true)), None);
    assert_eq!(with_card_detect(usart, None), Some(usart));
    assert_eq!(with_card_detect(usart, Some(("gpioc", 1))), None);
    assert_eq!(with_link(usart, None), Some(usart));
    assert_eq!(with_link(usart, Some((100, true))), None);
    assert_eq!(task_peripheral("spi1"), None);
}
