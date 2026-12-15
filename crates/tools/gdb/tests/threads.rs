// @relation(SPH-DBG-032, SPH-DBG-041, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the register reconstruction of a task that does not run, against synthetic memory.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_gdb::elf::Symbol;
use hs_sophron_gdb::layout::{Arch, Layout, LayoutError, SavedContext};
use hs_sophron_gdb::threads::{Registers, task_registers};

const PSP: u32 = 0x2001_0f00;
const NO_FP: u32 = 0xFFFF_FFFD;
const WITH_FP: u32 = 0xFFFF_FFED;
/// `e_flags` of a `thumbv7em-none-eabihf` executable: EABI version 5, hard float.
const HARD: u32 = 0x0500_0400;
/// `e_flags` of a `thumbv8m.main-none-eabi` executable: EABI version 5, soft float.
const SOFT: u32 = 0x0500_0200;
/// The size of a saved context of `armv7m-hf`.
const CONTEXT_BYTES: u64 = 108;

fn context(exc_return: u32) -> SavedContext {
    SavedContext {
        r4_r11: [4, 5, 6, 7, 8, 9, 10, 11],
        psp: PSP,
        control: 1,
        exc_return,
        s16_s31: core::array::from_fn(|index| 0x1600 + u32::try_from(index).unwrap()),
    }
}

/// The basic frame: r0 to r3, r12, lr, pc and xPSR.
fn basic_frame(xpsr: u32) -> [u32; 8] {
    [0, 1, 2, 3, 12, 0x0004_4011, 0x0004_4020, xpsr]
}

/// @relation(SPH-DBG-041, scope=function, role=Verifies)
#[test]
fn registers_of_a_task_without_floating_point_state() {
    let registers: Registers = task_registers(&context(NO_FP), &basic_frame(0x0100_0000), &[]);
    assert_eq!(
        &registers.core[..13],
        &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    );
    assert_eq!(registers.core[13], PSP + 32, "sp is above the basic frame");
    assert_eq!(registers.core[14], 0x0004_4011);
    assert_eq!(registers.core[15], 0x0004_4020);
    assert_eq!(registers.xpsr, 0x0100_0000);
    assert_eq!(registers.fpu, None);
}

/// @relation(SPH-DBG-041, scope=function, role=Verifies)
#[test]
fn stack_alignment_padding_is_added_to_sp() {
    let registers = task_registers(&context(NO_FP), &basic_frame(0x0100_0200), &[]);
    assert_eq!(
        registers.core[13],
        PSP + 32 + 4,
        "bit 9 of xPSR records a padding word"
    );
    assert_eq!(
        registers.xpsr, 0x0100_0000,
        "the padding bit is not part of the task state"
    );
}

/// @relation(SPH-DBG-041, scope=function, role=Verifies)
#[test]
fn registers_of_a_task_with_floating_point_state() {
    let extension: Vec<u32> = (0..18).map(|index| 0x0100 + index).collect();
    let registers = task_registers(&context(WITH_FP), &basic_frame(0x0100_0000), &extension);
    assert_eq!(
        registers.core[13],
        PSP + 104,
        "sp is above the extended frame"
    );
    let fpu = registers.fpu.expect("floating-point registers");
    assert_eq!(fpu.s[0], 0x0100, "s0 comes from the frame");
    assert_eq!(fpu.s[15], 0x010f);
    assert_eq!(fpu.s[16], 0x1600, "s16 comes from the saved context");
    assert_eq!(fpu.s[31], 0x160f);
    assert_eq!(fpu.fpscr, 0x0110);
}

fn symbol(name: &str, address: u64, size: u64) -> Symbol {
    Symbol {
        name: String::from(name),
        address,
        size,
    }
}

/// @relation(SPH-DBG-032, scope=function, role=Verifies)
#[test]
fn layout_is_found_by_symbol_and_checked_by_size() {
    let contexts = 33 * CONTEXT_BYTES;
    let symbols = vec![
        symbol(
            "_ZN22hs_sophron_arch_armv7m6target8CONTEXTS17hd41f00983b3e3b77E",
            0x2000_1278,
            contexts,
        ),
        symbol(
            "_ZN22hs_sophron_arch_armv7m6target7CURRENT17h914d255907632260E",
            0x2000_2068,
            4,
        ),
    ];
    let layout = Layout::find(&symbols, HARD).expect("layout");
    assert_eq!(layout.context_address(0), 0x2000_1278);
    assert_eq!(
        layout.context_address(2),
        0x2000_1278 + 2 * u32::try_from(CONTEXT_BYTES).unwrap()
    );
    assert_eq!(layout.current, 0x2000_2068);
    assert_eq!(layout.idle_index(), 32);

    let wrong = vec![
        symbol(
            "_ZN22hs_sophron_arch_armv7m6target8CONTEXTS17hd41f00983b3e3b77E",
            0x2000_1278,
            contexts + 4,
        ),
        symbols[1].clone(),
    ];
    assert_eq!(
        Layout::find(&wrong, HARD).unwrap_err(),
        LayoutError::Size("CONTEXTS")
    );
    assert_eq!(
        Layout::find(&symbols[1..], HARD).unwrap_err(),
        LayoutError::Missing("CONTEXTS")
    );
}

/// @relation(SPH-DBG-032, scope=function, role=Verifies)
#[test]
fn saved_context_decodes_from_little_endian_words() {
    let original = context(WITH_FP);
    let mut bytes = Vec::new();
    for word in original
        .r4_r11
        .iter()
        .chain([original.psp, original.control, original.exc_return].iter())
        .chain(original.s16_s31.iter())
    {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    assert_eq!(u64::try_from(bytes.len()).unwrap(), CONTEXT_BYTES);
    assert_eq!(SavedContext::decode(Arch::Armv7mHf, &bytes), Some(original));
    assert_eq!(SavedContext::decode(Arch::Armv7mHf, &bytes[..8]), None);
}

/// @relation(SPH-DBG-032, scope=function, role=Verifies)
#[test]
fn armv8m_layout_is_found_by_symbol_and_checked_by_size() {
    let symbols = vec![
        symbol(
            "_ZN22hs_sophron_arch_armv8m6target8CONTEXTS17h5869f40e2e343a1bE",
            0x3000_1678,
            33 * 48,
        ),
        symbol(
            "_ZN22hs_sophron_arch_armv8m6target7CURRENT17h94b9483810554ecdE",
            0x3000_1cac,
            4,
        ),
    ];
    let layout = Layout::find(&symbols, SOFT).expect("layout");
    assert_eq!(layout.arch, Arch::Armv8m);
    assert_eq!(
        Arch::Armv8m.context_bytes(),
        Some(48),
        "r4 to r11, psp, control, psplim, exc_return"
    );
    assert_eq!(layout.context_address(1), 0x3000_1678 + 48);
    assert_eq!(layout.index_of(0x3000_1678 + 96), Some(2));
    let mut wrong = symbols.clone();
    wrong[0].size += 4;
    assert_eq!(
        Layout::find(&wrong, SOFT).unwrap_err(),
        LayoutError::Size("CONTEXTS")
    );
}

/// @relation(SPH-DBG-032, SPH-DBG-041, scope=function, role=Verifies)
#[test]
fn armv8m_context_decodes_without_floating_point_state() {
    let mut bytes = Vec::new();
    for word in [
        4u32,
        5,
        6,
        7,
        8,
        9,
        10,
        11,
        PSP,
        1,
        0x3001_0000,
        0xFFFF_FF7D,
    ] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    let context = SavedContext::decode(Arch::Armv8m, &bytes).expect("a context");
    assert_eq!(context.r4_r11, [4, 5, 6, 7, 8, 9, 10, 11]);
    assert_eq!((context.psp, context.control), (PSP, 1));
    assert_eq!(
        context.exc_return, 0xFFFF_FF7D,
        "the word after the stack limit"
    );
    assert!(!context.has_fp_frame());
    let registers = task_registers(&context, &basic_frame(0x0100_0000), &[]);
    assert_eq!(registers.core[13], PSP + 32);
    assert_eq!(registers.fpu, None);
}

/// @relation(SPH-DBG-032, scope=function, role=Verifies)
#[test]
fn the_floating_point_abi_of_the_elf_header_selects_the_layer() {
    let v7m = |size| {
        vec![
            symbol(
                "_ZN22hs_sophron_arch_armv7m6target8CONTEXTS17hE",
                0x2000_1278,
                size,
            ),
            symbol(
                "_ZN22hs_sophron_arch_armv7m6target7CURRENT17hE",
                0x2000_2068,
                4,
            ),
        ]
    };
    let v8m = vec![
        symbol(
            "_ZN22hs_sophron_arch_armv8m6target8CONTEXTS17hE",
            0x3000_1678,
            33 * 48,
        ),
        symbol(
            "_ZN22hs_sophron_arch_armv8m6target7CURRENT17hE",
            0x3000_1cac,
            4,
        ),
    ];
    let hard = Layout::find(&v7m(33 * CONTEXT_BYTES), HARD).expect("armv7m-hf");
    assert_eq!(hard.arch, Arch::Armv7mHf);
    assert_eq!(
        Layout::find(&v7m(33 * CONTEXT_BYTES), SOFT).unwrap_err(),
        LayoutError::Unsupported("armv7m"),
        "the proxy holds no layout of the soft-float ARMv7-M layer"
    );
    assert_eq!(
        Layout::find(&v8m, HARD).unwrap_err(),
        LayoutError::Size("CONTEXTS"),
        "a hard-float ARMv8-M context is larger than a soft-float one"
    );
    for flags in [0x0500_0000, 0x0500_0600] {
        assert_eq!(
            Layout::find(&v8m, flags).unwrap_err(),
            LayoutError::FloatAbi,
            "flags 0x{flags:08x}"
        );
    }
    assert_eq!(SavedContext::decode(Arch::Armv7m, &[0; 128]), None);
}

/// @relation(SPH-DBG-032, scope=function, role=Verifies)
#[test]
fn armv8m_hf_layout_is_found_by_symbol_and_checked_by_size() {
    let symbols = vec![
        symbol(
            "_ZN22hs_sophron_arch_armv8m6target8CONTEXTS17hE",
            0x3000_1678,
            33 * 112,
        ),
        symbol(
            "_ZN22hs_sophron_arch_armv8m6target7CURRENT17hE",
            0x3000_2a00,
            4,
        ),
    ];
    let layout = Layout::find(&symbols, HARD).expect("layout");
    assert_eq!(layout.arch, Arch::Armv8mHf);
    assert_eq!(
        Arch::Armv8mHf.context_bytes(),
        Some(112),
        "r4 to r11, psp, control, psplim, exc_return, s16 to s31"
    );
    assert_eq!(layout.context_address(1), 0x3000_1678 + 112);
}

/// @relation(SPH-DBG-032, SPH-DBG-041, scope=function, role=Verifies)
#[test]
fn armv8m_hf_context_decodes_s16_to_s31_after_exc_return() {
    let mut words = vec![
        4u32,
        5,
        6,
        7,
        8,
        9,
        10,
        11,
        PSP,
        1,
        0x3001_0000,
        0xFFFF_FF6D,
    ];
    words.extend(16..32);
    let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    let context = SavedContext::decode(Arch::Armv8mHf, &bytes).expect("a context");
    assert_eq!(context.r4_r11, [4, 5, 6, 7, 8, 9, 10, 11]);
    assert_eq!((context.psp, context.control), (PSP, 1));
    assert_eq!(
        context.exc_return, 0xFFFF_FF6D,
        "the word after the stack limit"
    );
    assert!(context.has_fp_frame());
    let expected: Vec<u32> = (16..32).collect();
    assert_eq!(context.s16_s31.to_vec(), expected);
    assert_eq!(SavedContext::decode(Arch::Armv8mHf, &bytes[..48]), None);
}
