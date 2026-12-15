// @relation(SPH-LIB-DEV-015, SPH-LIB-DEV-016, SPH-LIB-DEV-017, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::collections::BTreeMap;

/// A fake MDIO bus with one LAN8742A at address 0. Each write lands in the register, and a reset
/// clears after `reset_reads` reads of BMCR.
struct FakeMdio {
    registers: BTreeMap<(u8, u8), u16>,
    writes: Vec<(u8, u8, u16)>,
    reset_reads: Option<u32>,
    fail: bool,
}

impl FakeMdio {
    fn lan8742a() -> FakeMdio {
        let mut registers = BTreeMap::new();
        registers.insert((0, PHYID1), 0x0007);
        registers.insert((0, PHYID2), 0xC131);
        registers.insert((0, BMSR), 0x7809);
        FakeMdio {
            registers,
            writes: Vec::new(),
            reset_reads: Some(2),
            fail: false,
        }
    }

    fn set(&mut self, register: u8, value: u16) {
        self.registers.insert((0, register), value);
    }
}

impl Mdio for FakeMdio {
    type Error = &'static str;

    fn read(&mut self, phy: u8, register: u8) -> Result<u16, &'static str> {
        if self.fail {
            return Err("bus");
        }
        let value = self
            .registers
            .get(&(phy, register))
            .copied()
            .unwrap_or(0xFFFF);
        if register == BMCR && value & BMCR_RESET != 0 {
            match self.reset_reads {
                Some(0) => {
                    self.registers.insert((phy, BMCR), value & !BMCR_RESET);
                }
                Some(reads) => self.reset_reads = Some(reads - 1),
                None => {}
            }
        }
        Ok(value)
    }

    fn write(&mut self, phy: u8, register: u8, value: u16) -> Result<(), &'static str> {
        if self.fail {
            return Err("bus");
        }
        self.writes.push((phy, register, value));
        self.registers.insert((phy, register), value);
        Ok(())
    }
}

const ONLY_100_FULL: Abilities = Abilities::TX100_FULL;

/// Polls until the reset ends and auto-negotiation starts.
fn negotiating(mdio: &mut FakeMdio) -> Phy {
    let mut phy = Phy::start(mdio, 0, &[LAN8742A], ONLY_100_FULL, 10).expect("a LAN8742A");
    for _ in 0..4 {
        assert_eq!(phy.poll(mdio), Ok(Event::None));
    }
    phy
}

/// @relation(SPH-LIB-DEV-015, scope=function, role=Verifies)
#[test]
fn the_sequence_resets_advertises_and_starts_auto_negotiation_in_order() {
    let mut mdio = FakeMdio::lan8742a();
    let _phy = negotiating(&mut mdio);
    assert_eq!(
        mdio.writes,
        vec![
            (0, BMCR, BMCR_RESET),
            (0, ANAR, 0x0101),
            (0, BMCR, BMCR_AUTONEG | BMCR_RESTART),
        ]
    );
}

/// @relation(SPH-LIB-DEV-015, scope=function, role=Verifies)
#[test]
fn the_link_comes_up_after_auto_negotiation_with_the_resolved_speed_and_duplex() {
    let mut mdio = FakeMdio::lan8742a();
    let mut phy = negotiating(&mut mdio);
    mdio.set(BMSR, 0x7809 | BMSR_AUTONEG_DONE);
    assert_eq!(phy.poll(&mut mdio), Ok(Event::None), "no link yet");
    mdio.set(BMSR, 0x7809 | BMSR_AUTONEG_DONE | BMSR_LINK);
    mdio.set(ANLPAR, 0x45E1);
    let link = Link {
        fast: true,
        full_duplex: true,
    };
    assert_eq!(phy.poll(&mut mdio), Ok(Event::Up(link)));
    assert_eq!(phy.link(), Some(link));
    assert_eq!(phy.poll(&mut mdio), Ok(Event::None), "no change");
}

/// @relation(SPH-LIB-DEV-015, scope=function, role=Verifies)
#[test]
fn a_lost_link_is_reported_and_negotiated_again() {
    let mut mdio = FakeMdio::lan8742a();
    let mut phy = negotiating(&mut mdio);
    mdio.set(BMSR, 0x7809 | BMSR_AUTONEG_DONE | BMSR_LINK);
    mdio.set(ANLPAR, 0x0181);
    assert!(matches!(phy.poll(&mut mdio), Ok(Event::Up(_))));
    mdio.set(BMSR, 0x7809);
    assert_eq!(phy.poll(&mut mdio), Ok(Event::Down));
    assert_eq!(phy.link(), None);
    assert_eq!(
        phy.poll(&mut mdio),
        Ok(Event::None),
        "no link without auto-negotiation"
    );
    mdio.set(BMSR, 0x7809 | BMSR_AUTONEG_DONE | BMSR_LINK);
    assert!(matches!(phy.poll(&mut mdio), Ok(Event::Up(_))));
}

/// @relation(SPH-LIB-DEV-016, scope=function, role=Verifies)
#[test]
fn a_phy_that_the_caller_does_not_accept_is_refused() {
    for (id1, id2) in [(0x0007, 0xC0F1), (0x0022, 0x1561), (0xFFFF, 0xFFFF), (0, 0)] {
        let mut mdio = FakeMdio::lan8742a();
        mdio.set(PHYID1, id1);
        mdio.set(PHYID2, id2);
        let result = Phy::start(&mut mdio, 0, &[LAN8742A], ONLY_100_FULL, 10);
        assert_eq!(result.err(), Some(Error::Identity(id1, id2)));
        assert!(mdio.writes.is_empty(), "no write to a wrong PHY");
    }
    let mut mdio = FakeMdio::lan8742a();
    mdio.set(PHYID2, 0xC13F);
    assert!(
        Phy::start(&mut mdio, 0, &[LAN8742A], ONLY_100_FULL, 10).is_ok(),
        "any revision"
    );
    let mut mdio = FakeMdio::lan8742a();
    let result = Phy::start(&mut mdio, 1, &[LAN8742A], ONLY_100_FULL, 10);
    assert_eq!(
        result.err(),
        Some(Error::Identity(0xFFFF, 0xFFFF)),
        "no PHY at address 1"
    );
}

/// @relation(SPH-LIB-DEV-015, scope=function, role=Verifies)
#[test]
fn a_reset_that_does_not_end_is_an_error() {
    let mut mdio = FakeMdio::lan8742a();
    mdio.reset_reads = None;
    let mut phy = Phy::start(&mut mdio, 0, &[LAN8742A], ONLY_100_FULL, 3).expect("a LAN8742A");
    for _ in 0..3 {
        assert_eq!(phy.poll(&mut mdio), Ok(Event::None));
    }
    assert_eq!(phy.poll(&mut mdio), Err(Error::ResetTimeout));
}

/// @relation(SPH-LIB-DEV-015, scope=function, role=Verifies)
#[test]
fn auto_negotiation_that_does_not_end_gives_no_link() {
    let mut mdio = FakeMdio::lan8742a();
    let mut phy = negotiating(&mut mdio);
    mdio.set(BMSR, 0x7809 | BMSR_LINK);
    for _ in 0..100 {
        assert_eq!(phy.poll(&mut mdio), Ok(Event::None));
    }
    assert_eq!(phy.link(), None);
}

/// @relation(SPH-LIB-DEV-015, scope=function, role=Verifies)
#[test]
fn a_partner_with_no_common_ability_is_an_error() {
    let mut mdio = FakeMdio::lan8742a();
    let mut phy = negotiating(&mut mdio);
    mdio.set(BMSR, 0x7809 | BMSR_AUTONEG_DONE | BMSR_LINK);
    mdio.set(ANLPAR, 0x0061);
    assert_eq!(phy.poll(&mut mdio), Err(Error::NoCommonAbility));
}

/// @relation(SPH-LIB-DEV-015, scope=function, role=Verifies)
#[test]
fn each_partner_advertisement_resolves_to_the_highest_common_ability() {
    let all = Abilities::T10_HALF
        .and(Abilities::T10_FULL)
        .and(Abilities::TX100_HALF)
        .and(Abilities::TX100_FULL);
    let link = |fast, full_duplex| Some(Link { fast, full_duplex });
    assert_eq!(resolve(all, 0x01E1), link(true, true));
    assert_eq!(resolve(all, 0x00E1), link(true, false));
    assert_eq!(resolve(all, 0x0061), link(false, true));
    assert_eq!(resolve(all, 0x0021), link(false, false));
    assert_eq!(resolve(all, 0x0001), None);
    assert_eq!(resolve(ONLY_100_FULL, 0x00E1), None);
    assert_eq!(resolve(ONLY_100_FULL, 0x01E1), link(true, true));
}

/// @relation(SPH-LIB-DEV-015, scope=function, role=Verifies)
#[test]
fn a_bus_failure_is_reported() {
    let mut mdio = FakeMdio::lan8742a();
    mdio.fail = true;
    assert_eq!(
        Phy::start(&mut mdio, 0, &[LAN8742A], ONLY_100_FULL, 10).err(),
        Some(Error::Bus("bus"))
    );
    let mut mdio = FakeMdio::lan8742a();
    let mut phy = Phy::start(&mut mdio, 0, &[LAN8742A], ONLY_100_FULL, 10).expect("a LAN8742A");
    mdio.fail = true;
    assert_eq!(phy.poll(&mut mdio), Err(Error::Bus("bus")));
    assert_eq!(phy.reset_polls(), 10);
}

/// @relation(SPH-LIB-DEV-016, SPH-LIB-DEV-017, scope=function, role=Verifies)
#[test]
fn a_ksz8091_of_any_revision_is_accepted_and_named() {
    for revision in [0x1560, 0x1561, 0x156F] {
        let mut mdio = FakeMdio::lan8742a();
        mdio.set(PHYID1, 0x0022);
        mdio.set(PHYID2, revision);
        let phy =
            Phy::start(&mut mdio, 0, &[LAN8742A, KSZ8091], ONLY_100_FULL, 10).expect("a KSZ8091");
        assert_eq!(phy.part(), KSZ8091);
        assert_eq!(phy.part().name, "KSZ8091");
        assert_eq!(mdio.writes, vec![(0, BMCR, BMCR_RESET)]);
    }
}

/// @relation(SPH-LIB-DEV-016, scope=function, role=Verifies)
#[test]
fn a_known_part_outside_the_accepted_list_is_refused() {
    let mut mdio = FakeMdio::lan8742a();
    let result = Phy::start(&mut mdio, 0, &[KSZ8091], ONLY_100_FULL, 10);
    assert_eq!(result.err(), Some(Error::Identity(0x0007, 0xC131)));
    assert!(mdio.writes.is_empty(), "no write to a refused PHY");
    let result = Phy::start(&mut mdio, 0, &[], ONLY_100_FULL, 10);
    assert_eq!(
        result.err(),
        Some(Error::Identity(0x0007, 0xC131)),
        "an empty list"
    );
    let phy = Phy::start(&mut mdio, 0, &[KSZ8091, LAN8742A], ONLY_100_FULL, 10).expect("accepted");
    assert_eq!(phy.part(), LAN8742A);
}

/// @relation(SPH-LIB-DEV-017, scope=function, role=Verifies)
#[test]
fn the_known_identities_are_those_of_the_data_sheets() {
    assert_eq!((LAN8742A.id1, LAN8742A.id2), (0x0007, 0xC130));
    assert_eq!((KSZ8091.id1, KSZ8091.id2), (0x0022, 0x1560));
    assert!(
        KSZ8091.matches(0x0022, 0x1561),
        "the KSZ8091 of the FRDM-A-S32K358"
    );
    assert!(!KSZ8091.matches(0x0022, 0x1570), "another model");
    assert!(!LAN8742A.matches(0x0022, 0xC131), "another OUI");
}
