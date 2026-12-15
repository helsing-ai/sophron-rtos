// @relation(SPH-PORT-026, SPH-BLD-016, SPH-BLD-021, SPH-BLD-022, SPH-BLD-025, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// @relation(SPH-PORT-026, scope=function, role=Verifies)
#[test]
fn the_console_uart_is_supported() {
    assert_eq!(task_peripheral("uart0"), Some(TaskPeripheral));
}

/// @relation(SPH-PORT-026, scope=function, role=Verifies)
#[test]
fn a_peripheral_without_support_is_not_found() {
    for name in ["uart1", "uart", "uart00", "", "UART0"] {
        assert_eq!(task_peripheral(name), None, "{name:?}");
    }
}

/// @relation(SPH-BLD-016, scope=function, role=Verifies)
#[test]
fn no_pin_is_a_peripheral_pin_on_the_emulator() {
    let uart0 = task_peripheral("uart0").into_iter().collect::<Vec<_>>();
    assert!(!is_peripheral_pin(&uart0, "gpioa", 0));
}

/// @relation(SPH-BLD-021, scope=function, role=Verifies)
#[test]
fn the_emulator_supports_no_shared_interrupt_line() {
    assert_eq!(interrupt_line("exti", "gpioa", 0, "rising", 6), None);
}

/// @relation(SPH-BLD-022, scope=function, role=Verifies)
#[test]
fn the_emulator_has_no_vbus_sensing() {
    assert_eq!(with_vbus_detect(TaskPeripheral, None), Some(TaskPeripheral));
    assert_eq!(with_vbus_detect(TaskPeripheral, Some(false)), None);
    assert_eq!(with_vbus_detect(TaskPeripheral, Some(true)), None);
}

/// @relation(SPH-BLD-025, scope=function, role=Verifies)
#[test]
fn the_emulator_has_no_card_detect_switch() {
    assert_eq!(with_card_detect(TaskPeripheral, None), Some(TaskPeripheral));
    assert_eq!(with_card_detect(TaskPeripheral, Some(("gpioa", 0))), None);
}
