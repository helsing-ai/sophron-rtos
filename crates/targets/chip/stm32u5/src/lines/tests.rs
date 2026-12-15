// @relation(SPH-CHIP-U5-014, SPH-BLD-021, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(clippy::expect_used, reason = "test code panics to report a failure")]
use super::*;

/// The user button B3 of the B-U585I-IOT02A: PC13, EXTI13, interrupt 24.
/// @relation(SPH-CHIP-U5-014, scope=function, role=Verifies)
#[test]
fn the_line_of_the_user_button_is_supported() {
    let line = interrupt_line("exti", "gpioc", 13, "both", 24).expect("PC13 is line 13");
    assert_eq!(
        line,
        InterruptLine {
            line: 13,
            port: 2,
            edge: Edge::Both,
            irq: 24
        }
    );
}

/// @relation(SPH-BLD-021, scope=function, role=Verifies)
#[test]
fn a_line_that_the_chip_cannot_have_is_refused() {
    assert_eq!(
        interrupt_line("gpdma", "gpioc", 13, "both", 24),
        None,
        "another controller"
    );
    assert_eq!(
        interrupt_line("exti", "gpioc", 12, "both", 24),
        None,
        "line is not the pin"
    );
    assert_eq!(
        interrupt_line("exti", "gpioj", 13, "both", 24),
        None,
        "no port J"
    );
    assert_eq!(
        interrupt_line("exti", "gpioc", 13, "up", 24),
        None,
        "no such edge"
    );
    assert_eq!(
        interrupt_line("exti", "gpioc", 13, "both", 40),
        None,
        "another interrupt"
    );
    assert_eq!(
        interrupt_line("exti", "gpioc", 16, "both", 27),
        None,
        "no line 16"
    );
}

/// Each line has its own interrupt: EXTI0 is interrupt 11 and EXTI15 is interrupt 26 (RM0456,
/// table 186).
/// @relation(SPH-CHIP-U5-014, scope=function, role=Verifies)
#[test]
fn each_line_has_the_interrupt_of_rm0456() {
    for line in 0..16_u8 {
        let irq = 11 + line;
        assert!(
            interrupt_line("exti", "gpioa", line, "rising", irq).is_some(),
            "line {line} on interrupt {irq}"
        );
    }
    assert_eq!(line_irq(16), None);
}

/// EXTI_EXTICR1 to EXTICR4 hold one byte for each line (RM0456, section 23.6.8).
/// @relation(SPH-CHIP-U5-014, scope=function, role=Verifies)
#[test]
fn the_port_selection_of_each_line_is_its_byte_of_exticr() {
    assert_eq!(port_selection(0), (0, 0), "EXTICR1, EXTI0");
    assert_eq!(port_selection(3), (0, 24), "EXTICR1, EXTI3");
    assert_eq!(port_selection(4), (1, 0), "EXTICR2, EXTI4");
    assert_eq!(port_selection(13), (3, 8), "EXTICR4, EXTI13");
    assert_eq!(port_selection(15), (3, 24), "EXTICR4, EXTI15");
    assert_eq!(line_bit(13), 1 << 13);
}

/// The edges of each setting. The match has no wildcard, so a new edge fails to build until this
/// test states its triggers.
/// @relation(SPH-CHIP-U5-014, scope=function, role=Verifies)
#[test]
fn each_edge_sets_its_triggers() {
    for edge in [Edge::Rising, Edge::Falling, Edge::Both] {
        let expected = match edge {
            Edge::Rising => (true, false),
            Edge::Falling => (false, true),
            Edge::Both => (true, true),
        };
        assert_eq!((rises(edge), falls(edge)), expected, "{edge:?}");
    }
}

/// The acknowledge clears the pending bit of the line of its interrupt, and no other bit.
/// @relation(SPH-CHIP-U5-014, scope=function, role=Verifies)
#[test]
fn only_the_line_of_the_interrupt_is_cleared() {
    let lines = [
        interrupt_line("exti", "gpioc", 13, "both", 24).expect("PC13"),
        interrupt_line("exti", "gpioe", 11, "rising", 22).expect("PE11"),
    ];
    assert_eq!(pending_bits(&lines, 24), 1 << 13);
    assert_eq!(pending_bits(&lines, 22), 1 << 11);
    assert_eq!(
        pending_bits(&lines, 61),
        0,
        "the console interrupt has no line"
    );
    assert_eq!(pending_bits(&[], 24), 0);
}
