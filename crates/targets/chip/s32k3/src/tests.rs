// @relation(SPH-CHIP-S32K3-001, SPH-CHIP-S32K3-002, SPH-CHIP-S32K3-004, SPH-CHIP-S32K3-005, SPH-CHIP-S32K3-011, SPH-CHIP-S32K3-012, SPH-PORT-075, SPH-PORT-076, SPH-CHIP-S32K3-007, SPH-CHIP-S32K3-008, SPH-PORT-026, SPH-BLD-031, SPH-CHIP-S32K3-013, SPH-CHIP-S32K3-014, SPH-CHIP-S32K3-016, SPH-CHIP-S32K3-017, SPH-CHIP-S32K3-018, SPH-CHIP-S32K3-019, SPH-CHIP-S32K3-020, SPH-CHIP-S32K3-021, SPH-CHIP-S32K3-022, SPH-PORT-084, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;

/// @relation(SPH-CHIP-S32K3-001, SPH-CHIP-S32K3-002, scope=function, role=Verifies)
#[test]
fn the_image_header_starts_cm7_0_at_the_vector_table_and_holds_nothing_else() {
    let header = image_header(0x0040_0800_u32);
    assert_eq!(header.marker, 0x5AA5_5AA5);
    assert_eq!(header.boot_configuration, 1, "CM7_0 only, non-secure boot");
    assert_eq!(header.cm7_0_start, 0x0040_0800);
    assert_eq!(header.reserved, 0xFFFF_FFFF);
    assert!(header.tail.iter().all(|word| *word == 0xFFFF_FFFF));
    assert_eq!(
        core::mem::size_of::<ImageHeader<u32>>(),
        256,
        "the header is 256 bytes"
    );
    // The lifecycle word pointer is at offset 0x24: word 9, which is word 5 of the tail.
    assert_eq!(header.tail[5], 0xFFFF_FFFF, "no lifecycle configuration");
}

/// @relation(SPH-PORT-075, SPH-CHIP-S32K3-004, scope=function, role=Verifies)
#[test]
fn the_chip_layer_serves_a_crystal_that_divides_the_vco() {
    assert_eq!(
        oscillator(16_000_000, "crystal"),
        Some(Oscillator {
            frequency_hz: 16_000_000
        })
    );
    assert_eq!(multiplier(16_000_000), Some(60));
    assert_eq!(multiplier(40_000_000), Some(24));
    assert_eq!(oscillator(16_000_000, "external"), None, "a crystal only");
    assert_eq!(oscillator(4_000_000, "crystal"), None, "below FXOSC");
    assert_eq!(oscillator(48_000_000, "crystal"), None, "above FXOSC");
    assert_eq!(
        oscillator(14_318_180, "crystal"),
        None,
        "no whole multiplier"
    );
    assert_eq!(PROCESSOR_HZ * PHI0_DIVIDER, VCO_HZ);
}

/// @relation(SPH-CHIP-S32K3-005, scope=function, role=Verifies)
#[test]
fn the_time_extends_the_counter_past_its_wrap() {
    let mut clock = Clock::START;
    assert_eq!(clock.update(1_000), 1_000);
    assert_eq!(clock.update(u32::MAX), u64::from(u32::MAX));
    assert_eq!(
        clock.update(5),
        u64::from(u32::MAX) + 6,
        "the counter wrapped"
    );
}

/// @relation(SPH-CHIP-S32K3-005, scope=function, role=Verifies)
#[test]
fn an_alarm_is_between_the_smallest_and_the_largest_distance() {
    assert_eq!(alarm_compare(100, 100, 600), 600);
    assert_eq!(alarm_compare(100, 100, 50), 102, "a past alarm comes soon");
    assert_eq!(
        alarm_compare(0, 0, u64::MAX),
        0xFFFF_0000,
        "a far alarm comes early and is set again"
    );
    assert_eq!(alarm_compare(0, u32::MAX, 10), 9, "the compare value wraps");
}

/// @relation(SPH-CHIP-S32K3-011, scope=function, role=Verifies)
#[test]
fn each_dma_master_has_its_domain() {
    assert_eq!(master_domain("edma"), Some(Domain::Dma));
    assert_eq!(master_domain("eth"), Some(Domain::Peripheral), "the GMAC");
    assert_eq!(
        master_domain("gmac0"),
        None,
        "the family names the GMAC `eth`"
    );
    assert_eq!(master_domain("usdhc"), Some(Domain::Peripheral));
    assert_eq!(master_domain("dma1"), None);
    assert_eq!(Domain::Cores.id(), 0);
    assert_eq!(Domain::Dma.id(), 1);
    assert_eq!(Domain::Peripheral.id(), 2);
}

/// @relation(SPH-CHIP-S32K3-012, SPH-PORT-076, scope=function, role=Verifies)
#[test]
fn a_dma_domain_reaches_only_its_buffers() {
    let buffers = [
        Buffer {
            base: 0x2040_1000,
            size: 0x200,
            domain: Domain::Dma,
        },
        Buffer {
            base: 0x2048_0000,
            size: 0x40,
            domain: Domain::Peripheral,
        },
    ];
    let plan = plan(&buffers).expect("a plan");
    let regions = &plan.regions[..plan.count];
    assert_eq!(regions.len(), CORE_AREAS.len() + 2);
    assert!(
        regions[..CORE_AREAS.len()]
            .iter()
            .all(|region| region.domain == Domain::Cores)
    );
    let dma: Vec<_> = regions
        .iter()
        .filter(|region| region.domain == Domain::Dma)
        .collect();
    assert_eq!(dma.len(), 1);
    assert_eq!(
        (dma[0].controller, dma[0].start, dma[0].end),
        (Controller::Sram01, 0x2040_1000, 0x2040_11FF)
    );
    let peripheral: Vec<_> = regions
        .iter()
        .filter(|region| region.domain == Domain::Peripheral)
        .collect();
    assert_eq!(
        (
            peripheral[0].controller,
            peripheral[0].start,
            peripheral[0].end
        ),
        (Controller::Sram2Tcm, 0x2048_0000, 0x2048_003F)
    );
}

/// @relation(SPH-CHIP-S32K3-012, scope=function, role=Verifies)
#[test]
fn a_buffer_that_no_descriptor_can_hold_is_refused() {
    let one = |base, size| {
        plan(&[Buffer {
            base,
            size,
            domain: Domain::Dma,
        }])
    };
    assert_eq!(one(0x2040_1010, 0x20), Err(PlanError::NotAligned));
    assert_eq!(one(0x2040_1000, 0x10), Err(PlanError::NotAligned));
    assert_eq!(one(0x2040_1000, 0), Err(PlanError::NotAligned));
    assert_eq!(
        one(0x2000_0000, 0x20),
        Err(PlanError::OutsideMemory),
        "the local DTCM"
    );
    assert_eq!(
        one(0x2047_FFE0, 0x40),
        Err(PlanError::OutsideMemory),
        "across two controllers"
    );
    let many: Vec<Buffer> = (0..16)
        .map(|index| Buffer {
            base: 0x2040_0000 + index * 0x20,
            size: 0x20,
            domain: Domain::Dma,
        })
        .collect();
    assert_eq!(plan(&many), Err(PlanError::NoDescriptor), "MRC1 holds 16");
    assert!(
        plan(&many[..15]).is_ok(),
        "one descriptor of domain 0 and 15 buffers"
    );
}

/// @relation(SPH-CHIP-S32K3-008, SPH-BLD-031, scope=function, role=Verifies)
#[test]
fn a_controlled_pin_is_an_output_of_its_level_and_pull() {
    let red = controlled_pin("ptg", 29, "low", "none").expect("PTG29");
    assert_eq!(red.pin, 221, "MSCR 221 = 6 * 32 + 29");
    assert!(!red.high);
    assert_eq!(red.mscr, 1 << 21, "OBE, no pull, GPIO source");
    let blue = controlled_pin("ptf", 23, "high", "down").expect("PTF23");
    assert_eq!(blue.pin, 183);
    assert!(blue.high);
    assert_eq!(blue.mscr, (1 << 21) | (1 << 13), "OBE and pull-down");
    let up = controlled_pin("pta", 0, "low", "up").expect("PTA0");
    assert_eq!(up.mscr, (1 << 21) | (1 << 13) | (1 << 11));
}

/// @relation(SPH-BLD-031, scope=function, role=Verifies)
#[test]
fn a_pin_the_chip_does_not_have_is_refused() {
    assert_eq!(controlled_pin("pti", 0, "low", "none"), None, "no port I");
    assert_eq!(
        controlled_pin("pta", 32, "low", "none"),
        None,
        "32 pins per port"
    );
    assert_eq!(
        controlled_pin("pth", 13, "low", "none"),
        None,
        "PTH12 is the last pin"
    );
    assert!(controlled_pin("pth", 12, "low", "none").is_some());
    assert_eq!(
        controlled_pin("pta", 1, "on", "none"),
        None,
        "no such level"
    );
    assert_eq!(
        controlled_pin("pta", 1, "low", "keeper"),
        None,
        "no such pull"
    );
    assert_eq!(
        safe_state_stop("lpuart6"),
        None,
        "the safe state stops no peripheral"
    );
    assert_eq!(pin_count("ptb"), 32);
    assert_eq!(pin_count("gpioa"), 0);
}

/// @relation(SPH-PORT-026, SPH-CHIP-S32K3-007, scope=function, role=Verifies)
#[test]
fn the_console_peripheral_has_its_clock_and_its_pins() {
    let uart = task_peripheral("lpuart6").expect("LPUART6");
    assert_eq!(
        uart.clock,
        ClockGate {
            partition: 1,
            request: 80
        }
    );
    assert_eq!(uart.pins[0].pin, 16, "TX on PTA16");
    assert_eq!(uart.pins[0].mscr, (1 << 21) | 5, "OBE, source LPUART6_TX");
    assert_eq!(uart.pins[1].pin, 15, "RX on PTA15");
    assert_eq!(uart.pins[1].input, Some((193, 2)), "IMCR 193 selects PTA15");
}

/// @relation(SPH-PORT-026, scope=function, role=Verifies)
#[test]
fn a_peripheral_the_layer_does_not_serve_is_refused() {
    let uart = task_peripheral("lpuart6").expect("LPUART6");
    assert_eq!(task_peripheral("lpuart0"), None);
    assert!(is_peripheral_pin(&[uart], "pta", 16));
    assert!(!is_peripheral_pin(&[uart], "pta", 17));
    assert_eq!(with_vbus_detect(uart, Some(true)), None);
    assert_eq!(with_card_detect(uart, Some(("pta", 1))), None);
    assert_eq!(with_vbus_detect(uart, None), Some(uart));
}

/// @relation(SPH-CHIP-S32K3-012, SPH-CHIP-S32K3-014, scope=function, role=Verifies)
#[test]
fn a_region_descriptor_opens_its_span_to_its_domain_only_and_is_locked() {
    let region = Region {
        controller: Controller::Sram01,
        start: 0x2040_1000,
        end: 0x2040_11FF,
        domain: Domain::Dma,
    };
    let words = region_words(&region);
    assert_eq!(words[0], 0x2040_1000);
    assert_eq!(words[1], 0x2040_11FF, "the last byte, with bits 4 to 0 set");
    assert_eq!(
        words[2],
        0b011 << 3,
        "D1ACP = secure read and write; D0, D2, D3 none"
    );
    assert_eq!(words[3], 0xE000_0000, "VLD and LK2 = 11b");
    assert_eq!(access_word(Domain::Cores), 0b011);
    assert_eq!(access_word(Domain::Peripheral), 0b011 << 6);
}

/// @relation(SPH-CHIP-S32K3-011, SPH-CHIP-S32K3-014, scope=function, role=Verifies)
#[test]
fn each_initiator_gets_a_locked_assignment_to_its_domain() {
    assert_eq!(
        core_assignment(Domain::Cores),
        0xC000_0000,
        "DFMT0, VLD, LK1, DID 0"
    );
    assert_eq!(
        dma_assignment(Domain::Dma),
        0xE000_0011,
        "DFMT1, VLD, LK1, secure, privileged, DID 1"
    );
    assert_eq!(dma_assignment(Domain::Peripheral), 0xE000_0012);
}

/// @relation(SPH-CHIP-S32K3-013, scope=function, role=Verifies)
#[test]
fn the_slot_of_a_peripheral_comes_from_its_base() {
    assert_eq!(peripheral_slot(0x4034_0000), Some(208), "LPUART6");
    assert_eq!(peripheral_slot(0x4027_4000), Some(157), "STM_0");
    assert_eq!(peripheral_slot(0x4029_0000), Some(164), "SIUL2");
    assert_eq!(peripheral_slot(0x4048_4000), Some(289), "GMAC0");
    assert_eq!(peripheral_slot(0x4026_0000), Some(152), "MSCM");
    assert_eq!(peripheral_slot(0x3FFF_C000), None);
    assert_eq!(peripheral_slot(0x4060_0000), None);
}

/// @relation(SPH-CHIP-S32K3-013, scope=function, role=Verifies)
#[test]
fn the_slots_of_the_boot_rom_are_not_written() {
    assert!(!writable_slot(155));
    assert!(!writable_slot(231));
    assert!(writable_slot(208));
}

/// @relation(SPH-BLD-037, scope=function, role=Verifies)
#[test]
fn the_chip_layer_accepts_no_pin_of_a_board_yet() {
    let peripheral = crate::task_peripheral("lpuart6").expect("lpuart6");
    assert_eq!(crate::board_pin("pta", 0, 0, "push-pull"), None);
    assert_eq!(crate::with_pins(peripheral, &[]), Some(peripheral));
    assert_eq!(crate::with_pins(peripheral, &[crate::BoardPin]), None);
}

/// @relation(SPH-CHIP-S32K3-016, SPH-PORT-026, scope=function, role=Verifies)
#[test]
fn eth_is_the_gmac_with_req33_of_partition_2() {
    let eth = task_peripheral("eth").expect("eth");
    assert_eq!(
        eth.clock,
        ClockGate {
            partition: 2,
            request: 33
        }
    );
    assert!(eth.ethernet);
    assert!(!task_peripheral("lpuart6").expect("LPUART6").ethernet);
    assert_eq!(GMAC_IRQ, 224);
}

/// The MSCR index of a pin: 32 times its port, A to H, plus its number.
fn mscr_of(port: &str, number: u32) -> u32 {
    pin_index(port, number).expect("a pin of the S32K358")
}

/// @relation(SPH-CHIP-S32K3-017, scope=function, role=Verifies)
#[test]
fn eth_gives_each_rmii_output_its_pin_and_source() {
    let eth = task_peripheral("eth").expect("eth");
    let outputs = [
        (mscr_of("ptd", 17), 0b0011, false, "MDC"),
        (mscr_of("ptc", 18), 0b0001, true, "TXD0"),
        (mscr_of("ptb", 29), 0b1000, true, "TXD1"),
        (mscr_of("pte", 9), 0b0110, true, "TX_EN"),
    ];
    for (pin, source, dse, name) in outputs {
        let function = eth.pins.iter().find(|f| f.pin == pin).expect(name);
        assert_eq!(function.mscr & MSCR_OBE, MSCR_OBE, "{name}");
        assert_eq!(function.mscr & 0xF, source, "{name}");
        assert_eq!(
            function.mscr & MSCR_DSE != 0,
            dse,
            "{name}: DSE only on a pad that has it"
        );
        assert_eq!(function.input, None, "{name}");
    }
}

/// @relation(SPH-CHIP-S32K3-017, scope=function, role=Verifies)
#[test]
fn eth_gives_each_rmii_input_its_pin_and_input_multiplexer() {
    let eth = task_peripheral("eth").expect("eth");
    let inputs = [
        (mscr_of("ptd", 16), 803, 0b0010, "MDIO"),
        (mscr_of("ptc", 19), 808, 0b0110, "REF_CLK"),
        (mscr_of("ptc", 14), 806, 0b0100, "RXD0"),
        (mscr_of("ptb", 24), 807, 0b0100, "RXD1"),
        (mscr_of("ptc", 15), 804, 0b0010, "CRS_DV"),
    ];
    for (pin, table_imcr, source, name) in inputs {
        let function = eth.pins.iter().find(|f| f.pin == pin).expect(name);
        assert_eq!(function.mscr & MSCR_IBE, MSCR_IBE, "{name}");
        assert_eq!(function.input, Some((table_imcr - 512, source)), "{name}");
    }
    let mdio = eth.pins.iter().find(|f| f.pin == 112).expect("MDIO");
    assert_eq!(
        mdio.mscr,
        MSCR_OBE | MSCR_IBE | 0b0011,
        "MDIO drives and reads"
    );
    assert_eq!(
        eth.pins.len(),
        9,
        "no RX_ER: the GMAC does not use it in RMII"
    );
    assert!(!is_peripheral_pin(&[eth], "ptc", 16), "RX_ER on PTC16");
    assert!(
        !is_peripheral_pin(&[eth], "pte", 21),
        "the PHY reset on PTE21"
    );
}

/// @relation(SPH-CHIP-S32K3-018, scope=function, role=Verifies)
#[test]
fn the_rmii_selection_keeps_each_other_bit_of_dcmrwf1() {
    assert_eq!(rmii_selected(0), 0x80);
    assert_eq!(
        rmii_selected(0xFFFF_FFFF),
        0xFFFF_FFBF,
        "MAC_CONF_SEL = 0b10"
    );
    assert_eq!(rmii_selected(0x0000_0040), 0x80, "RGMII becomes RMII");
    assert_eq!(rmii_selected(0x8000_0003), 0x8000_0083);
}

/// @relation(SPH-CHIP-S32K3-019, SPH-CHIP-S32K3-020, scope=function, role=Verifies)
#[test]
fn the_rmii_clock_words_select_source_24_and_divide_for_the_speed() {
    assert_eq!(MUX_CSC_RMII, 0x1800_0004, "SELCTL 24 and CLK_SW");
    assert_eq!(rmii_divider(100), Some(0x8001_0000), "50 MHz / 2 = 25 MHz");
    assert_eq!(rmii_divider(10), Some(0x8013_0000), "50 MHz / 20 = 2.5 MHz");
    assert_eq!(rmii_divider(1000), None);
    assert_eq!(MUX_DC_BY_ONE, 0x8000_0000);
    assert!(
        switched_to_rmii(0x1802_0004),
        "the status of the FRDM-A-S32K358 after the switch"
    );
    assert!(!switched_to_rmii(0x0008_0000), "the reset value: FIRC");
    assert!(
        !switched_to_rmii(0x0004_0000),
        "the target clock did not run"
    );
    assert!(!switched_to_rmii(0x1804_0004), "SWTRG = 0b010");
}

/// @relation(SPH-CHIP-S32K3-021, scope=function, role=Verifies)
#[test]
fn the_bus_clock_of_the_gmac_is_aips_plat_clk() {
    assert_eq!(
        AIPS_PLAT_HZ * 2,
        PROCESSOR_HZ,
        "MUX_0 divides AIPS_PLAT_CLK by 2"
    );
    assert_eq!(AIPS_PLAT_HZ, 120_000_000);
}

/// @relation(SPH-CHIP-S32K3-022, SPH-PORT-084, scope=function, role=Verifies)
#[test]
fn eth_takes_a_link_of_10_or_100_mbit_s_and_no_other_peripheral_takes_one() {
    let eth = task_peripheral("eth").expect("eth");
    assert_eq!(eth.rmii_divider, None);
    let fast = with_link(eth, Some((100, true))).expect("100 Mbit/s");
    assert_eq!(fast.rmii_divider, rmii_divider(100));
    let slow = with_link(eth, Some((10, false))).expect("10 Mbit/s");
    assert_eq!(slow.rmii_divider, rmii_divider(10));
    assert_eq!(with_link(eth, Some((1000, true))), None);
    assert_eq!(with_link(eth, None), None, "eth needs its link");
    let uart = task_peripheral("lpuart6").expect("LPUART6");
    assert_eq!(with_link(uart, None), Some(uart));
    assert_eq!(with_link(uart, Some((100, true))), None);
}

/// @relation(SPH-CHIP-S32K3-001, scope=function, role=Verifies)
#[test]
fn the_layer_serves_the_s32k3_and_boots_cm7_0_only() {
    assert_eq!(CHIP_NAME, "s32k3");
    assert_eq!(
        BOOT_CONFIGURATION & 1,
        1,
        "CM7_0_ENABLE: the boot ROM starts CM7_0, the core of the lockstep pair"
    );
    assert_eq!(
        image_header(0_u32)
            .tail
            .iter()
            .filter(|word| **word != UNUSED)
            .count(),
        0,
        "the header gives no start address of CM7_2"
    );
}

/// The list of DMA buffers of `entries`, as the build tool writes it.
fn list_of(entries: &[(&str, u32, u32)]) -> Vec<u8> {
    let mut bytes = vec![0u8; hs_sophron_table::dma_len(entries.len())];
    hs_sophron_table::encode_dma(entries, &mut bytes).expect("the list encodes");
    bytes
}

/// @relation(SPH-BLD-042, SPH-CHIP-S32K3-011, scope=function, role=Verifies)
#[test]
fn the_dma_buffers_come_from_the_list_with_the_domain_of_each_master() {
    let list = list_of(&[("eth", 0x2040_0000, 0x4000), ("edma", 0x2040_8000, 0x20)]);
    assert_eq!(
        dma_buffers::<2>(&list),
        Ok([
            Buffer {
                base: 0x2040_0000,
                size: 0x4000,
                domain: Domain::Peripheral
            },
            Buffer {
                base: 0x2040_8000,
                size: 0x20,
                domain: Domain::Dma
            },
        ])
    );
    assert_eq!(dma_buffers::<0>(&list_of(&[])), Ok([]));
    assert_eq!(dma_buffer_count(&list), Some(2));
    assert_eq!(dma_buffer_count(&list[..8]), None);
}

/// @relation(SPH-BLD-042, SPH-CHIP-S32K3-011, scope=function, role=Verifies)
#[test]
fn a_list_that_the_chip_layer_cannot_use_gives_no_buffers() {
    let list = list_of(&[("eth", 0x2040_0000, 0x4000)]);
    assert_eq!(
        dma_buffers::<2>(&list),
        Err(ListError::Malformed),
        "another count"
    );
    let mut broken = list.clone();
    broken[0] = 0;
    assert_eq!(dma_buffers::<1>(&broken), Err(ListError::Malformed));
    let mut name = list;
    name[8 + 4] = b'x';
    assert_eq!(
        dma_buffers::<1>(&name),
        Err(ListError::Malformed),
        "no padding"
    );
    let unknown = list_of(&[("dma1", 0x2040_0000, 0x20)]);
    assert_eq!(dma_buffers::<1>(&unknown), Err(ListError::UnknownMaster));
}
