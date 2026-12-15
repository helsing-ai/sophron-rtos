// @relation(SPH-CHIP-RP2350-001, SPH-CHIP-RP2350-002, SPH-CHIP-RP2350-003, SPH-CHIP-RP2350-004, SPH-CHIP-RP2350-005, SPH-CHIP-RP2350-006, SPH-CHIP-RP2350-007, SPH-CHIP-RP2350-008, SPH-CHIP-RP2350-009, SPH-BLD-033, SPH-PORT-075, SPH-PORT-085, SPH-CHIP-RP2350-010, SPH-CHIP-RP2350-028, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;
use hs_sophron_table::{REGION_DEVICE, REGION_READ, REGION_WRITE, RegionEntry};

/// @relation(SPH-CHIP-RP2350-002, scope=function, role=Verifies)
#[test]
fn the_boot_block_is_a_closed_loop_of_one_secure_arm_image_def() {
    assert_eq!(IMAGE_DEF[0], 0xffff_ded3, "PICOBIN_BLOCK_MARKER_START");
    assert_eq!(IMAGE_DEF[4], 0xab12_3579, "PICOBIN_BLOCK_MARKER_END");
    // Item IMAGE_TYPE (0x42), size 1 word, flags: EXE, Secure, Arm, RP2350 (datasheet 5.9.3.1).
    assert_eq!(IMAGE_DEF[1] & 0xff, 0x42);
    assert_eq!((IMAGE_DEF[1] >> 8) & 0xff, 1);
    assert_eq!(IMAGE_DEF[1] >> 16, 0x1021);
    // Item LAST (0xff) with the size of the items, and a relative link of 0 to the block itself.
    assert_eq!(IMAGE_DEF[2] & 0xff, 0xff);
    assert_eq!(IMAGE_DEF[3], 0, "the block loop holds this block only");
}

/// @relation(SPH-PORT-075, SPH-CHIP-RP2350-003, scope=function, role=Verifies)
#[test]
fn the_chip_layer_serves_a_crystal_of_whole_megahertz_up_to_15_mhz() {
    assert_eq!(
        oscillator(12_000_000, "crystal"),
        Some(Oscillator {
            frequency_hz: 12_000_000
        })
    );
    assert_eq!(
        oscillator(1_000_000, "crystal").map(|o| o.frequency_hz),
        Some(1_000_000)
    );
    assert_eq!(
        oscillator(15_000_000, "crystal").map(|o| o.frequency_hz),
        Some(15_000_000)
    );
    assert_eq!(
        oscillator(16_000_000, "crystal"),
        None,
        "above the range of XOSC_CTRL"
    );
    assert_eq!(
        oscillator(12_500_000, "crystal"),
        None,
        "no whole tick of 1 µs"
    );
    assert_eq!(
        oscillator(12_000_000, "external"),
        None,
        "the layer starts a crystal only"
    );
}

/// @relation(SPH-CHIP-RP2350-003, scope=function, role=Verifies)
#[test]
fn the_tick_is_one_microsecond_of_the_crystal() {
    assert_eq!(ticks_per_us(12_000_000), Some(12));
    assert_eq!(
        ticks_per_us(12_500_000),
        None,
        "not a whole number of megahertz"
    );
    assert_eq!(ticks_per_us(0), None);
}

/// @relation(SPH-CHIP-RP2350-004, scope=function, role=Verifies)
#[test]
fn an_alarm_is_at_least_two_and_at_most_the_compare_range_away() {
    assert_eq!(
        alarm_target(100, 100),
        (102, 102),
        "an alarm in the past fires at once"
    );
    assert_eq!(alarm_target(100, 500), (500, 500));
    let far = alarm_target(0x1_0000_0000, u64::MAX).0;
    assert_eq!(far, 0x1_0000_0000 + MAX_ALARM_US, "the low 32 bits compare");
    assert_eq!(
        alarm_target(u64::MAX - 1, 0),
        (u64::MAX, u32::MAX),
        "both bounds saturate at the end of the time"
    );
    assert_eq!(ALARM_IRQ, 0, "TIMER0_IRQ_0");
}

const UART0: RegionEntry = RegionEntry {
    base: 0x4007_0000,
    size: 0x1000,
    attributes: REGION_READ | REGION_WRITE | REGION_DEVICE,
};
const DATA: RegionEntry = RegionEntry {
    base: 0x2001_0000,
    size: 0x1000,
    attributes: REGION_READ | REGION_WRITE,
};

fn endpoint(name_base: u32) -> Endpoint {
    *ENDPOINTS
        .iter()
        .find(|endpoint| endpoint.base == name_base)
        .expect("an endpoint")
}

/// @relation(SPH-CHIP-RP2350-005, SPH-PORT-064, scope=function, role=Verifies)
#[test]
fn only_the_peripherals_of_device_regions_open_to_tasks() {
    let regions = [DATA, UART0];
    let opened_names: Vec<u32> = ENDPOINTS
        .iter()
        .filter(|endpoint| opened(**endpoint, &regions))
        .map(|endpoint| endpoint.base)
        .collect();
    assert_eq!(opened_names, vec![0x4007_0000], "UART0 only");
    // A data region over SRAM opens nothing, and a region of another peripheral opens only that one.
    assert!(
        !opened(endpoint(0x4008_8000), &regions),
        "SPI1 stays closed"
    );
}

/// @relation(SPH-CHIP-RP2350-005, scope=function, role=Verifies)
#[test]
fn the_access_word_sets_or_clears_su_and_keeps_the_rest() {
    // Reset value: DBG, DMA, CORE1, CORE0, SP and SU set (0xfc).
    let open = access_word(endpoint(0x4007_0000), 0xfc, &[UART0]);
    assert_eq!(open, 0xacce_00fc);
    let closed = access_word(endpoint(0x4008_8000), 0xfc, &[UART0]);
    assert_eq!(closed, 0xacce_00f8, "SU clear, the other bits kept");
    assert_eq!(closed & ACCESS_SU, 0);
}

/// @relation(SPH-CHIP-RP2350-006, SPH-BLD-033, scope=function, role=Verifies)
#[test]
fn spi1_has_the_pins_of_the_card_slot_and_its_reset_bit() {
    let spi1 = task_peripheral("spi1").expect("supported");
    assert_eq!(spi1.reset, 1 << 19);
    let pins: Vec<u8> = spi1.pins.iter().map(|pin| pin.pin).collect();
    assert_eq!(pins, vec![30, 31, 40]);
    assert!(spi1.pins.iter().all(|pin| pin.function == 1), "FUNCSEL SPI");
    assert!(is_peripheral_pin(&[spi1], "gpio", 40));
    assert!(
        !is_peripheral_pin(&[spi1], "gpio", 43),
        "the chip select is not an SPI pin"
    );
}

/// @relation(SPH-BLD-033, scope=function, role=Verifies)
#[test]
fn a_window_names_four_pins_of_the_bank() {
    let window = task_peripheral("gpio40_43").expect("a window");
    assert_eq!(window.window, Some(40));
    assert_eq!(window.reset, 0, "a window has no reset of its own");
    assert!(task_peripheral("gpio41_44").is_none(), "not aligned to 4");
    assert!(task_peripheral("gpio48_51").is_none(), "past the bank");
    assert!(task_peripheral("gpio40_42").is_none(), "not four pins");
}

/// @relation(SPH-BLD-033, scope=function, role=Verifies)
#[test]
fn the_pins_of_a_window_are_numbered_in_the_bank() {
    assert_eq!(pin_count("gpio"), 48);
    assert_eq!(
        pin_count("gpio40_43"),
        48,
        "pins of a window are numbered in the bank"
    );
    assert_eq!(pin_count("spi1"), 0);
    let spi1 = task_peripheral("spi1").expect("supported");
    assert_eq!(
        port_pins(&[spi1], &[true], "gpio40_43"),
        1 << 40,
        "RX of SPI1 is in the window"
    );
    assert_eq!(port_pins(&[spi1], &[false], "gpio40_43"), 0);
}

/// @relation(SPH-CHIP-RP2350-007, scope=function, role=Verifies)
#[test]
fn a_restart_resets_only_the_peripherals_that_it_counts() {
    let spi1 = task_peripheral("spi1").expect("supported");
    let uart0 = task_peripheral("uart0").expect("supported");
    assert_eq!(reset_mask(&[spi1, uart0], &[true, false]), 1 << 19);
    assert_eq!(
        reset_mask(&[spi1, uart0], &[true, true]),
        (1 << 19) | (1 << 26)
    );
}

/// @relation(SPH-CHIP-RP2350-008, SPH-PORT-059, scope=function, role=Verifies)
#[test]
fn a_controlled_pin_has_its_level_and_its_pull_and_no_isolation() {
    let pin = controlled_pin("gpio", 22, "low", "down").expect("supported");
    assert_eq!(pin.pin, 22);
    assert!(!pin.high);
    assert_eq!(pin.pad & PAD_PDE, PAD_PDE);
    assert_eq!(pin.pad & PAD_PUE, 0);
    assert_eq!(pin.pad & PAD_ISO, 0, "the isolation is removed");
    assert_eq!(pin.pad & PAD_IE, PAD_IE);
}

/// @relation(SPH-CHIP-RP2350-008, scope=function, role=Verifies)
#[test]
fn a_controlled_pin_outside_the_bank_or_of_an_unknown_kind_is_refused() {
    assert!(
        controlled_pin("gpio", 48, "low", "down").is_none(),
        "past the bank"
    );
    assert!(
        controlled_pin("gpioa", 1, "low", "down").is_none(),
        "not the bank"
    );
    assert!(controlled_pin("gpio", 1, "middle", "down").is_none());
    assert!(controlled_pin("gpio", 1, "low", "sideways").is_none());
}

/// @relation(SPH-CHIP-RP2350-009, SPH-PORT-061, scope=function, role=Verifies)
#[test]
fn the_safe_state_holds_the_named_peripherals_in_reset() {
    let pwm = safe_state_stop("pwm").expect("supported");
    let uart1 = safe_state_stop("uart1").expect("supported");
    assert_eq!(safe_state_resets(&[pwm, uart1]), (1 << 16) | (1 << 27));
    assert!(
        safe_state_stop("spi1").is_none(),
        "not a stop of this chip layer"
    );
    assert_eq!(SAFE_STATE_ENTERED, 0x5afe_5afe);
}

/// @relation(SPH-CHIP-RP2350-001, scope=function, role=Verifies)
#[test]
fn the_chip_layer_names_itself_for_the_board_check() {
    assert_eq!(CHIP_NAME, "rp2350");
}

/// @relation(SPH-CHIP-RP2350-011, scope=function, role=Verifies)
#[test]
fn the_plls_give_48_mhz_and_150_mhz_from_a_12_mhz_crystal() {
    let usb = usb_setting(12_000_000).expect("a USB setting");
    assert_eq!((usb.feedback, usb.post1, usb.post2), (100, 5, 5));
    assert_eq!(USB_HZ * usb.post1 * usb.post2, 12_000_000 * usb.feedback);
    assert_eq!(usb.prim(), 0x0005_5000);
    let sys = sys_setting(12_000_000).expect("a system setting");
    assert_eq!((sys.feedback, sys.post1, sys.post2), (125, 5, 2));
    assert_eq!(SYS_HZ * sys.post1 * sys.post2, 12_000_000 * sys.feedback);
    assert_eq!(sys.prim(), 0x0005_2000);
    // clk_sys is at least 10 % faster than clk_usb (RP2350-E12).
    const _: () = assert!(SYS_HZ * 10 >= USB_HZ * 11);
}

/// @relation(SPH-CHIP-RP2350-011, scope=function, role=Verifies)
#[test]
fn a_crystal_that_gives_no_whole_feedback_divider_has_no_setting() {
    assert_eq!(usb_setting(11_000_000), None);
    assert_eq!(sys_setting(4_000_000), None, "below the 5 MHz reference");
    assert_eq!(usb_setting(0), None);
}

/// @relation(SPH-CHIP-RP2350-011, SPH-BLD-022, scope=function, role=Verifies)
#[test]
fn the_usb_controller_needs_the_vbus_sensing_and_takes_its_reset_bit() {
    let usb = task_peripheral("usbctrl").expect("the USB controller");
    assert!(usb.usb);
    assert_eq!(usb.reset, 1 << 28);
    assert_eq!(with_vbus_detect(usb, None), None);
    let sensed = with_vbus_detect(usb, Some(false)).expect("a USB peripheral");
    assert!(!sensed.vbus_detect);
    assert!(
        with_vbus_detect(usb, Some(true))
            .expect("sensed")
            .vbus_detect
    );
    let spi = task_peripheral("spi1").expect("SPI1");
    assert_eq!(with_vbus_detect(spi, Some(false)), None);
}

/// The write that opens an SRAM bank to core 0 sets CORE0 and SP, keeps each other bit of the
/// earlier value, and carries the password; the bank of core 1 that the earlier domain closed to core
/// 0 is open after it.
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[test]
fn an_sram_bank_closed_by_an_earlier_domain_opens_to_core_0() {
    let core1_only = BUS_DBG | BUS_CORE1 | BUS_NSP | BUS_NSU;
    let (offset, value) = open_to_core0(4, core1_only);
    assert_eq!(offset, 0x01c + 4 * 4);
    assert_eq!(value & 0xFFFF_0000, PASSWORD);
    assert_eq!(value & 0xFF, core1_only | BUS_CORE0 | BUS_SP);
    let (last, _) = open_to_core0(SRAM_BANKS - 1, 0);
    assert_eq!(last, 0x01c + 4 * 9, "SRAM9 is the last bank");
    let (_, open) = open_to_core0(0, 0xFF);
    assert_eq!(open & 0xFF, 0xFF, "an open bank stays open");
}

/// ACCESSCTRL gives the DMA a permission for each peripheral, not for each SRAM address, so the chip
/// layer claims no DMA isolation. The claim is a constant, so the compiler checks it.
/// @relation(SPH-CHIP-RP2350-010, SPH-PORT-062, scope=function, role=Verifies)
#[test]
fn the_chip_layer_claims_no_dma_isolation() {
    const _: () = assert!(!DMA_ISOLATION);
}

/// The clock enables are WAKE_EN0, WAKE_EN1, SLEEP_EN0 and SLEEP_EN1 at offsets 0x0ac to 0x0b8 of
/// CLOCKS, each with its reset value: each enable set, and the reserved bit 31 of the second register
/// of each pair clear. CLK_SYS_TIMER0 (bit 19) and CLK_REF_TICKS (bit 17) of SLEEP_EN1 keep the time
/// base running in the SLEEP state (RP2350 datasheet, sections 8.1.3.5 and 8.1.7).
/// @relation(SPH-CHIP-RP2350-028, scope=function, role=Verifies)
#[test]
fn the_clock_enables_are_the_reset_values_of_the_four_registers() {
    assert_eq!(CLOCK_ENABLES_OFFSET, 0x0ac, "WAKE_EN0");
    assert_eq!(CLOCK_ENABLES_OFFSET + 4 * 3, 0x0b8, "SLEEP_EN1");
    assert_eq!(
        CLOCK_ENABLES,
        [0xFFFF_FFFF, 0x7FFF_FFFF, 0xFFFF_FFFF, 0x7FFF_FFFF]
    );
    let sleep_en1 = CLOCK_ENABLES[3];
    assert_ne!(sleep_en1 & (1 << 19), 0, "CLK_SYS_TIMER0");
    assert_ne!(sleep_en1 & (1 << 17), 0, "CLK_REF_TICKS");
}
