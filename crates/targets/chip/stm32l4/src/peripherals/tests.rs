// @relation(SPH-CHIP-L4-021, SPH-CHIP-L4-004, SPH-CHIP-L4-022, SPH-CHIP-L4-023, SPH-CHIP-L4-006, SPH-CHIP-L4-025, SPH-CHIP-L4-026, SPH-CHIP-L4-028, SPH-CHIP-L4-024, SPH-CHIP-L4-032, SPH-CHIP-L4-033, SPH-CHIP-L4-034, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(clippy::expect_used, reason = "test code panics to report a failure")]
use super::*;
use crate::pins::board_pin;
use hs_sophron_shim_core::{DeviceAreas, TaskAreas, area_holds, region_permitted};
use hs_sophron_table::{REGION_DEVICE, REGION_READ, REGION_WRITE, RegionEntry};

/// A pin of a board declaration.
fn at(port: &str, number: u32, function: u32, output: &str) -> BoardPin {
    board_pin(port, number, function, output).expect("a pin of the package")
}

/// A device region of a task.
fn device(base: u32, size: u32) -> RegionEntry {
    RegionEntry {
        base,
        size,
        attributes: REGION_READ | REGION_WRITE | REGION_DEVICE,
    }
}

/// A device region of a task with read access and no write access.
fn read_only_device(base: u32, size: u32) -> RegionEntry {
    RegionEntry {
        base,
        size,
        attributes: REGION_READ | REGION_DEVICE,
    }
}

/// Tells whether the shim core accepts the region at boot for a task of the safety band or of
/// another band, with the areas of this chip layer (SPH-SHIM-072).
fn accepted(region: &RegionEntry, safety_task: bool) -> bool {
    let areas = TaskAreas {
        memory: &[],
        chip: DeviceAreas {
            all: &TASK_PERIPHERAL_AREAS,
            safety: &SAFETY_TASK_AREAS,
            read_only: &READ_ONLY_AREAS,
        },
        board: DeviceAreas::NONE,
    };
    region_permitted(region, safety_task, &areas)
}

/// Tells whether a task area holds the region.
fn permitted(region: &RegionEntry) -> bool {
    TASK_PERIPHERAL_AREAS
        .iter()
        .any(|area| area_holds(area, region))
}

/// USART1, I2C1 and CAN1 of a board, with pins on GPIOA and GPIOB.
fn board_peripherals() -> [TaskPeripheral; 3] {
    let usart1 = with_pins(
        task_peripheral("usart1").expect("supported"),
        Vec::leak(vec![
            at("gpioa", 9, 7, "push-pull"),
            at("gpioa", 10, 7, "push-pull"),
        ]),
    );
    let i2c1 = with_pins(
        task_peripheral("i2c1").expect("supported"),
        Vec::leak(vec![
            at("gpiob", 6, 4, "open-drain"),
            at("gpiob", 7, 4, "open-drain"),
        ]),
    );
    let can1 = with_pins(
        task_peripheral("can1").expect("supported"),
        Vec::leak(vec![
            at("gpioa", 11, 9, "push-pull"),
            at("gpioa", 12, 9, "push-pull"),
        ]),
    );
    [
        usart1.expect("PA9 and PA10 carry USART1"),
        i2c1.expect("PB6 and PB7 carry I2C1"),
        can1.expect("PA11 and PA12 carry CAN1"),
    ]
}

/// The task areas are the blocks of SPH-CHIP-L4-021 at the addresses of RM0394, table 2, and the
/// bootloader record region of SPH-CHIP-L4-004.
/// @relation(SPH-CHIP-L4-021, SPH-CHIP-L4-004, scope=function, role=Verifies)
#[test]
fn the_task_areas_are_the_blocks_of_the_requirement() {
    let expected = [
        (0x4800_0000, 0x400),
        (0x4800_0400, 0x400),
        (0x4800_0800, 0x400),
        (0x4800_1C00, 0x400),
        (0x4001_3800, 0x400),
        (0x4000_4400, 0x400),
        (0x4002_0000, 0x400),
        (0x4000_5400, 0x400),
        (0x4000_6400, 0x400),
        (0x4000_3000, 0x400),
        (0x5004_0000, 0x400),
        (0x4000_2800, 0x400),
        (0x4002_2000, 0x400),
        (0x1FFF_7500, 0x100),
        (0x2000_0000, 0x100),
    ];
    let areas: Vec<(u32, u32)> = TASK_PERIPHERAL_AREAS
        .iter()
        .map(|area| (area.base, area.size))
        .collect();
    assert_eq!(areas, expected);
}

/// No task area holds a register block of the chip layer: RCC, PWR, EXTI, SYSCFG or TIM2
/// (SPH-CHIP-L4-021, SPH-SHIM-072).
/// @relation(SPH-CHIP-L4-021, scope=function, role=Verifies)
#[test]
fn no_task_area_holds_a_block_of_the_chip_layer() {
    let chip_blocks = [
        ("RCC", 0x4002_1000),
        ("PWR", 0x4000_7000),
        ("EXTI", 0x4001_0400),
        ("SYSCFG", 0x4001_0000),
        ("TIM2", 0x4000_0000),
        ("CRC", 0x4002_3000),
    ];
    for (name, base) in chip_blocks {
        assert!(!permitted(&device(base, 0x400)), "{name} is a task area");
    }
}

/// The RTC block and the flash interface are task areas of one block each, with no clock and no
/// reset that the chip layer pulses for them (SPH-CHIP-L4-032, SPH-CHIP-L4-033).
/// @relation(SPH-CHIP-L4-032, SPH-CHIP-L4-033, scope=function, role=Verifies)
#[test]
fn the_rtc_and_the_flash_interface_are_one_block_each() {
    for (name, base) in [("rtc", 0x4000_2800), ("flash_interface", 0x4002_2000)] {
        assert!(permitted(&device(base, 0x400)), "{name}");
        assert!(!permitted(&device(base, 0x800)), "{name} larger");
        let peripheral = task_peripheral(name).expect("supported");
        assert_eq!(peripheral.clock, NO_CLOCK, "{name}");
        assert_eq!(peripheral.reset, NO_CLOCK, "{name}");
        assert!(peripheral.signals.is_empty(), "{name}");
    }
}

/// The RTC and the flash interface go to a safety task only, because each holds a control of the
/// whole chip (SPH-CHIP-L4-032, SPH-CHIP-L4-033, SPH-PORT-105).
/// @relation(SPH-CHIP-L4-032, SPH-CHIP-L4-033, scope=function, role=Verifies)
#[test]
fn the_rtc_and_the_flash_interface_go_to_a_safety_task_only() {
    for (name, base, size) in [
        ("rtc", 0x4000_2800, 0x400),
        ("flash_interface", 0x4002_2000, 0x400),
    ] {
        assert!(
            accepted(&device(base, size), true),
            "{name} to a safety task"
        );
        assert!(!accepted(&device(base, size), false), "{name} to a QM task");
    }
    for (name, base) in [("usart1", 0x4001_3800), ("can1", 0x4000_6400)] {
        assert!(accepted(&device(base, 0x400), false), "{name} to a QM task");
    }
}

/// The calibration area goes to its owner with read access only: the shim core refuses a region over
/// it that grants write access (SPH-CHIP-L4-034, SPH-PORT-107).
/// @relation(SPH-CHIP-L4-034, scope=function, role=Verifies)
#[test]
fn the_calibration_area_is_read_only() {
    assert!(accepted(&read_only_device(0x1FFF_7500, 0x100), false));
    assert!(!accepted(&device(0x1FFF_7500, 0x100), false));
    assert!(!accepted(&device(0x1FFF_7500, 0x100), true));
    assert!(
        !accepted(&read_only_device(0x1FFF_7400, 0x200), false),
        "a larger region"
    );
}

/// No page of the main flash is a task area: the flash layout of a product is a fact of its board,
/// not of the chip (SPH-CHIP-L4-021).
/// @relation(SPH-CHIP-L4-021, scope=function, role=Verifies)
#[test]
fn no_page_of_the_main_flash_is_a_task_area() {
    for base in (0x0800_0000..0x0804_0000).step_by(0x800) {
        assert!(!permitted(&device(base, 0x800)), "{base:#x}");
    }
}

/// The factory calibration area is one PMSAv7 region of 256 bytes that holds VREFINT_CAL at
/// 0x1FFF75AA, and no other part of system memory is a task area: not the system bootloader, the OTP
/// area or the option bytes (SPH-CHIP-L4-034).
/// @relation(SPH-CHIP-L4-034, scope=function, role=Verifies)
#[test]
fn only_the_calibration_area_of_system_memory_is_a_task_area() {
    let region = device(0x1FFF_7500, 0x100);
    assert!(permitted(&region));
    assert!(region.size.is_power_of_two() && region.base.is_multiple_of(region.size));
    assert!((0x1FFF_7500..0x1FFF_7600).contains(&0x1FFF_75AA_u32));
    for (name, base, size) in [
        ("system bootloader", 0x1FFF_0000, 0x400),
        ("OTP", 0x1FFF_7000, 0x400),
        ("option bytes", 0x1FFF_7800, 0x100),
        ("larger region", 0x1FFF_7400, 0x200),
    ] {
        assert!(!permitted(&device(base, size)), "{name}");
    }
    let calibration = task_peripheral("calibration").expect("supported");
    assert_eq!(calibration.clock, NO_CLOCK);
    assert_eq!(calibration.reset, NO_CLOCK);
}

/// The bootloader record region is one PMSAv7 region: 256 bytes on its own alignment, which a task
/// area holds, and no byte of it past 0x200000FF (SPH-CHIP-L4-004).
/// @relation(SPH-CHIP-L4-004, scope=function, role=Verifies)
#[test]
fn the_bootloader_record_region_is_one_region_that_a_task_area_holds() {
    let region = device(0x2000_0000, 0x100);
    assert!(permitted(&region));
    assert!(region.size.is_power_of_two() && region.base.is_multiple_of(region.size));
    assert!(!permitted(&device(0x2000_0000, 0x200)), "a larger region");
    let records = task_peripheral("boot_records").expect("supported");
    assert_eq!(records.clock, NO_CLOCK);
    assert_eq!(records.reset, NO_CLOCK);
    assert!(records.signals.is_empty());
}

/// The clocks of the peripherals of a board are those of USART1, I2C1, CAN1 and of GPIOA and GPIOB, and no other
/// (SPH-CHIP-L4-022).
/// @relation(SPH-CHIP-L4-022, scope=function, role=Verifies)
#[test]
fn only_the_clocks_of_the_task_peripherals_and_their_ports_run() {
    let enables = clock_enables(&board_peripherals());
    assert_eq!(enables.ahb1, 0);
    assert_eq!(enables.ahb2, 0b11, "GPIOAEN and GPIOBEN");
    assert_eq!(enables.apb1, APB1_I2C1 | APB1_CAN1);
    assert_eq!(enables.apb2, APB2_USART1);
    assert_eq!(APB1_I2C1, 1 << 21);
    assert_eq!(APB1_CAN1, 1 << 25);
    assert_eq!(APB2_USART1, 1 << 14);
    assert_eq!(port_clock(Pin { port: 7, number: 0 }), 1 << 7, "GPIOHEN");
}

/// The reset of the peripherals of the tasks holds their own bits and no bit of a GPIO port, so that
/// the reset of a peripheral changes no pin (SPH-CHIP-L4-006).
/// @relation(SPH-CHIP-L4-006, scope=function, role=Verifies)
#[test]
fn the_reset_holds_no_gpio_port() {
    let mut peripherals = board_peripherals().to_vec();
    peripherals.push(task_peripheral("gpiob").expect("supported"));
    peripherals.push(task_peripheral("dma1").expect("supported"));
    let bits = reset_bits(&peripherals);
    assert_eq!(bits.ahb2, 0, "no GPIO port is reset");
    assert_eq!(bits.ahb1, AHB1_DMA1);
    assert_eq!(bits.apb1, APB1_I2C1 | APB1_CAN1);
    assert_eq!(bits.apb2, APB2_USART1);
}

/// I2C1 runs from the HSI16 and USART1 from PCLK2 (SPH-CHIP-L4-024).
/// @relation(SPH-CHIP-L4-024, scope=function, role=Verifies)
#[test]
fn the_kernel_clocks_are_hsi16_for_i2c1_and_pclk2_for_usart1() {
    let kernel = kernel_clocks(&board_peripherals());
    assert!(kernel.hsi16);
    assert_eq!(kernel.clear, CCIPR_USART1SEL | CCIPR_I2C1SEL);
    assert_eq!(kernel.set, I2C1SEL_HSI16);
    assert_eq!(I2C1SEL_HSI16, 0b10 << 12);
    let without_i2c = kernel_clocks(&board_peripherals()[..1]);
    assert!(!without_i2c.hsi16);
}

/// Each signal takes one pin of the table of SPH-CHIP-L4-023, with its function and output stage; a pin of
/// another function, a second pin of one signal or a missing pin is refused.
/// @relation(SPH-CHIP-L4-023, scope=function, role=Verifies)
#[test]
fn the_pins_of_each_peripheral_obey_the_table() {
    let usart1 = task_peripheral("usart1").expect("supported");
    let alternate = Vec::leak(vec![
        at("gpiob", 6, 7, "push-pull"),
        at("gpiob", 7, 7, "open-drain"),
    ]);
    assert!(with_pins(usart1, alternate).is_some(), "PB6 and PB7");
    let wrong_function = Vec::leak(vec![
        at("gpioa", 9, 4, "push-pull"),
        at("gpioa", 10, 7, "push-pull"),
    ]);
    assert!(with_pins(usart1, wrong_function).is_none());
    let one = Vec::leak(vec![at("gpioa", 9, 7, "push-pull")]);
    assert!(with_pins(usart1, one).is_none(), "RX has no pin");
    let i2c1 = task_peripheral("i2c1").expect("supported");
    let push_pull = Vec::leak(vec![
        at("gpiob", 6, 4, "push-pull"),
        at("gpiob", 7, 4, "open-drain"),
    ]);
    assert!(
        with_pins(i2c1, push_pull).is_none(),
        "SCL must be open-drain"
    );
    let can1 = task_peripheral("can1").expect("supported");
    let other = Vec::leak(vec![
        at("gpiob", 8, 9, "push-pull"),
        at("gpiob", 9, 9, "push-pull"),
    ]);
    assert!(with_pins(can1, other).is_some(), "PB8 and PB9");
}

/// The pins of the peripherals of the tasks are known to the build, so that it refuses a chip select,
/// a line or an output pin on one of them (SPH-BLD-016).
/// @relation(SPH-CHIP-L4-023, scope=function, role=Verifies)
#[test]
fn the_pins_of_the_task_peripherals_are_known() {
    let peripherals = board_peripherals();
    assert!(is_peripheral_pin(&peripherals, "gpioa", 9));
    assert!(is_peripheral_pin(&peripherals, "gpiob", 7));
    assert!(
        !is_peripheral_pin(&peripherals, "gpioa", 8),
        "PA8 is no pin of the peripherals"
    );
    assert!(
        !is_peripheral_pin(&peripherals, "gpiob", 2),
        "PB2 is no pin of the peripherals"
    );
    let port_a = port_pins(&peripherals, &[true, true, true], "gpioa");
    assert_eq!(port_a, (1 << 9) | (1 << 10) | (1 << 11) | (1 << 12));
    assert_eq!(pin_count("gpioa"), 16);
    assert_eq!(pin_count("gpiod"), 0);
}

/// Each peripheral of the table is a peripheral of the chip layer, and an unknown name, a USB
/// peripheral, a card controller and a network link are refused.
/// @relation(SPH-CHIP-L4-021, scope=function, role=Verifies)
#[test]
fn only_the_peripherals_of_the_table_are_served() {
    for (name, _) in TASK_PERIPHERALS {
        assert!(task_peripheral(name).is_some(), "{name}");
    }
    assert!(task_peripheral("tim2").is_none(), "TIM2 is the time base");
    assert!(task_peripheral("rcc").is_none());
    let usart1 = task_peripheral("usart1").expect("supported");
    assert!(with_vbus_detect(usart1, Some(true)).is_none());
    assert!(with_card_detect(usart1, Some(("gpioa", 0))).is_none());
    assert!(with_link(usart1, Some((100, true))).is_none());
    assert!(with_vbus_detect(usart1, None).is_some());
}

/// The ADC is one block of 0x400 bytes that holds the registers of ADC1 (0x000 to 0x0B4) and the
/// common registers (0x300 to 0x30C), with its clock and reset bit 13 of RCC_AHB2ENR and RCC_AHB2RSTR
/// and SYSCLK as its kernel clock (SPH-CHIP-L4-025).
/// @relation(SPH-CHIP-L4-025, scope=function, role=Verifies)
#[test]
fn the_adc_holds_its_common_registers_and_runs_from_sysclk() {
    assert!(permitted(&device(0x5004_0000, 0x400)));
    assert!(
        permitted(&device(0x5004_0300, 0x10)),
        "the common registers"
    );
    let adc = task_peripheral("adc").expect("supported");
    assert_eq!(adc.clock.ahb2, 1 << 13, "ADCEN");
    assert_eq!(adc.reset.ahb2, 1 << 13, "ADCRST");
    assert!(adc.analog);
    let kernel = kernel_clocks(&[adc]);
    assert_eq!(
        (kernel.clear, kernel.set),
        (0b11 << 28, 0b11 << 28),
        "ADCSEL = SYSCLK"
    );
    assert!(!kernel.hsi16);
}

/// The ADC takes any of its analog inputs with the function 0, at least one, and no other pin
/// (SPH-CHIP-L4-026).
/// @relation(SPH-CHIP-L4-026, scope=function, role=Verifies)
#[test]
fn the_adc_takes_only_its_analog_inputs() {
    let adc = task_peripheral("adc").expect("supported");
    let rails = Vec::leak(vec![
        at("gpioa", 0, 0, "push-pull"),
        at("gpioa", 1, 0, "push-pull"),
    ]);
    let with_rails = with_pins(adc, rails).expect("PA0 and PA1 are ADC1_IN5 and ADC1_IN6");
    assert_eq!(
        clock_enables(&[with_rails]).ahb2,
        (1 << 13) | 1,
        "ADCEN and GPIOAEN"
    );
    let one = Vec::leak(vec![at("gpiob", 1, 0, "push-pull")]);
    assert!(with_pins(adc, one).is_some(), "PB1 is ADC1_IN16");
    let not_analog = Vec::leak(vec![at("gpioa", 8, 0, "push-pull")]);
    assert!(with_pins(adc, not_analog).is_none(), "PA8 has no ADC input");
    let with_function = Vec::leak(vec![at("gpioa", 0, 1, "push-pull")]);
    assert!(
        with_pins(adc, with_function).is_none(),
        "an alternate function"
    );
    assert!(with_pins(adc, &[]).is_none(), "no pin");
    let pins = port_pins(&[with_rails], &[true], "gpioa");
    assert_eq!(pins, 0b11, "the pins of the ADC are known to the build");
}

/// A restart resets the ADC, USART1, USART2, I2C1, CAN1 and DMA1 through RCC, puts back the held pins of a GPIO
/// port, and leaves the IWDG, the RTC, the flash interface and the RAM and system memory areas (SPH-CHIP-L4-028). The match has no wildcard, so a new
/// action fails the build of the test until the test names it.
/// @relation(SPH-CHIP-L4-028, scope=function, role=Verifies)
#[test]
fn a_restart_resets_each_peripheral_with_a_reset_bit() {
    for (name, peripheral) in TASK_PERIPHERALS {
        let action = restart_action(&peripheral);
        let expected = match action {
            RestartAction::Reset => {
                ["adc", "usart1", "usart2", "i2c1", "can1", "dma1"].contains(&name)
            }
            RestartAction::RestorePins(port) => {
                name.starts_with("gpio") && Some(port) == peripheral.gpio
            }
            RestartAction::Keep => [
                "iwdg",
                "rtc",
                "flash_interface",
                "calibration",
                "boot_records",
            ]
            .contains(&name),
        };
        assert!(expected, "{name}: {action:?}");
    }
    let adc = task_peripheral("adc").expect("supported");
    assert_eq!(restart_action(&adc), RestartAction::Reset);
    assert_eq!(reset_bits(&[adc]).ahb2, AHB2_ADC, "ADCRST");
}

/// Gives USART2 with TX on PA2 and RX on PA3, the console pins of a board.
fn usart2_on_pa2_pa3() -> TaskPeripheral {
    let usart2 = task_peripheral("usart2").expect("supported");
    let console = Vec::leak(vec![
        at("gpioa", 2, 7, "push-pull"),
        at("gpioa", 3, 7, "push-pull"),
    ]);
    with_pins(usart2, console).expect("PA2 and PA3 carry USART2")
}

/// USART2 takes TX on PA2 and RX on PA3 with AF7, or RX on PA15 with AF3, and no pin of LPUART1 on
/// AF8 (SPH-CHIP-L4-023).
/// @relation(SPH-CHIP-L4-023, scope=function, role=Verifies)
#[test]
fn usart2_takes_pa2_and_pa3_or_pa15() {
    let usart2 = usart2_on_pa2_pa3();
    let rx_on_pa15 = Vec::leak(vec![
        at("gpioa", 2, 7, "push-pull"),
        at("gpioa", 15, 3, "push-pull"),
    ]);
    assert!(with_pins(usart2, rx_on_pa15).is_some(), "RX on PA15");
    let lpuart1 = Vec::leak(vec![
        at("gpioa", 2, 8, "push-pull"),
        at("gpioa", 3, 8, "push-pull"),
    ]);
    assert!(with_pins(usart2, lpuart1).is_none(), "AF8 is LPUART1");
    let pa15_on_af7 = Vec::leak(vec![
        at("gpioa", 2, 7, "push-pull"),
        at("gpioa", 15, 7, "push-pull"),
    ]);
    assert!(with_pins(usart2, pa15_on_af7).is_none());
    assert!(is_peripheral_pin(&[usart2], "gpioa", 2));
    assert!(!is_peripheral_pin(&[usart2], "gpioa", 7), "PA7 stays free");
}

/// The clock and the reset of USART2 are bit 17 of RCC_APB1ENR1 and RCC_APB1RSTR1, and its kernel
/// clock is PCLK1 at 80 MHz (SPH-CHIP-L4-021, SPH-CHIP-L4-022, SPH-CHIP-L4-024).
/// @relation(SPH-CHIP-L4-021, SPH-CHIP-L4-022, SPH-CHIP-L4-024, scope=function, role=Verifies)
#[test]
fn usart2_runs_from_pclk1() {
    let usart2 = usart2_on_pa2_pa3();
    let enables = clock_enables(&[usart2]);
    assert_eq!(enables.apb1, APB1_USART2);
    assert_eq!(enables.ahb2, 1, "GPIOAEN");
    assert_eq!(APB1_USART2, 1 << 17);
    assert_eq!(reset_bits(&[usart2]).apb1, APB1_USART2);
    let kernel = kernel_clocks(&[usart2]);
    assert_eq!(
        (kernel.clear, kernel.set, kernel.hsi16),
        (CCIPR_USART2SEL, 0, false)
    );
    assert_eq!(CCIPR_USART2SEL, 0b11 << 2);
    assert_eq!(USART_KERNEL_HZ, 80_000_000);
}
