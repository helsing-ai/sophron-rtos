// @relation(SPH-PORT-026, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;

/// @relation(SPH-PORT-026, scope=function, role=Verifies)
#[test]
fn equal_names_are_the_same() {
    assert!(same_name("usart2", "usart2"));
    assert!(same_name("", ""));
}

/// @relation(SPH-PORT-026, scope=function, role=Verifies)
#[test]
fn a_prefix_or_another_case_is_not_the_same() {
    for (first, second) in [
        ("usart2", "usart"),
        ("usart", "usart2"),
        ("usart2", "usart3"),
        ("usart2", "USART2"),
        ("usart2", ""),
        ("", "usart2"),
    ] {
        assert!(!same_name(first, second), "{first:?} and {second:?}");
    }
}
