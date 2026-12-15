// @relation(SPH-CHIP-H7-011, SPH-BLD-021, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(clippy::expect_used, reason = "test code panics to report a failure")]
use super::*;

/// @relation(SPH-CHIP-H7-011, scope=function, role=Verifies)
#[test]
fn the_data_ready_line_of_the_imu_is_supported() {
    let line = interrupt_line("exti", "gpioe", 4, "rising", 10).expect("PE4 is line 4");
    assert_eq!(
        line,
        InterruptLine {
            line: 4,
            port: 4,
            edge: Edge::Rising,
            irq: 10
        }
    );
}

/// @relation(SPH-BLD-021, scope=function, role=Verifies)
#[test]
fn a_line_that_the_chip_cannot_have_is_refused() {
    assert_eq!(
        interrupt_line("dma", "gpioe", 4, "rising", 10),
        None,
        "another controller"
    );
    assert_eq!(
        interrupt_line("exti", "gpioe", 5, "rising", 10),
        None,
        "line is not the pin"
    );
    assert_eq!(
        interrupt_line("exti", "gpioz", 4, "rising", 10),
        None,
        "no such port"
    );
    assert_eq!(
        interrupt_line("exti", "gpioe", 4, "up", 10),
        None,
        "no such edge"
    );
    assert_eq!(
        interrupt_line("exti", "gpioe", 4, "rising", 23),
        None,
        "another interrupt"
    );
    assert_eq!(
        interrupt_line("exti", "gpioe", 16, "rising", 40),
        None,
        "no line 16"
    );
}

/// @relation(SPH-CHIP-H7-011, scope=function, role=Verifies)
#[test]
fn each_line_has_the_interrupt_of_rm0433() {
    for line in 0..16_u8 {
        let irq = match line {
            0..=4 => 6 + line,
            5..=9 => 23,
            _ => 40,
        };
        assert!(
            interrupt_line("exti", "gpioa", line, "both", irq).is_some(),
            "line {line} on interrupt {irq}"
        );
    }
}

/// @relation(SPH-CHIP-H7-011, scope=function, role=Verifies)
#[test]
fn the_port_selection_of_each_line_is_its_field_of_exticr() {
    assert_eq!(port_selection(0), (0, 0), "EXTICR1, EXTI0");
    assert_eq!(port_selection(3), (0, 12), "EXTICR1, EXTI3");
    assert_eq!(port_selection(4), (1, 0), "EXTICR2, EXTI4");
    assert_eq!(port_selection(15), (3, 12), "EXTICR4, EXTI15");
    assert_eq!(line_bit(4), 1 << 4);
}

/// @relation(SPH-CHIP-H7-011, scope=function, role=Verifies)
#[test]
fn only_the_interrupt_of_an_owned_line_is_acknowledged() {
    let lines = [interrupt_line("exti", "gpioe", 4, "rising", 10).expect("PE4")];
    assert!(is_line_irq(&lines, 10));
    assert!(
        !is_line_irq(&lines, 38),
        "the console interrupt has no line"
    );
    assert!(!is_line_irq(&[], 10));
}
