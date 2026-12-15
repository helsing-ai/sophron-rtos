// @relation(SPH-LIB-DEV-015, SPH-LIB-DEV-016, SPH-LIB-DEV-017, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! An Ethernet PHY on MDIO, through the IEEE 802.3 Clause 22 registers (SPH-LIB-DEV-015), with a
//! check of its identity against the parts that the caller accepts (SPH-LIB-DEV-016). The core gives
//! the identity of each part that a board of Sophron carries (SPH-LIB-DEV-017).
//!
//! The core holds no time and no MAC. The caller gives an [`Mdio`] bus, starts the PHY with
//! [`Phy::start`], and calls [`Phy::poll`] at an interval of its choice: each call makes one step,
//! and reports the link when it changes. A reset or an auto-negotiation that does not end within a
//! number of polls that the caller gives is an error.

/// The access to the Clause 22 registers of the PHYs on one MDIO bus.
pub trait Mdio {
    /// The error of the bus.
    type Error;
    /// Reads register `register` of the PHY at address `phy`.
    fn read(&mut self, phy: u8, register: u8) -> Result<u16, Self::Error>;
    /// Writes `value` into register `register` of the PHY at address `phy`.
    fn write(&mut self, phy: u8, register: u8, value: u16) -> Result<(), Self::Error>;
}

/// The basic control register.
pub const BMCR: u8 = 0;
/// The basic status register.
pub const BMSR: u8 = 1;
/// The first identity register: bits 3 to 18 of the organisationally unique identifier.
pub const PHYID1: u8 = 2;
/// The second identity register: bits 19 to 24 of the identifier, the model and the revision.
pub const PHYID2: u8 = 3;
/// The auto-negotiation advertisement register.
pub const ANAR: u8 = 4;
/// The auto-negotiation link partner ability register.
pub const ANLPAR: u8 = 5;

/// BMCR: the reset, which clears itself when it ends.
pub const BMCR_RESET: u16 = 1 << 15;
/// BMCR: auto-negotiation is on.
pub const BMCR_AUTONEG: u16 = 1 << 12;
/// BMCR: restart auto-negotiation.
pub const BMCR_RESTART: u16 = 1 << 9;
/// BMSR: auto-negotiation has ended.
pub const BMSR_AUTONEG_DONE: u16 = 1 << 5;
/// BMSR: the link is up. The bit latches low, so a read after a loss shows the loss one time.
pub const BMSR_LINK: u16 = 1 << 2;
/// ANAR and ANLPAR: the IEEE 802.3 selector field.
pub const SELECTOR_8023: u16 = 0x0001;

/// The revision bits of PHYID2, which the identity check ignores.
pub const ID2_REVISION: u16 = 0x000F;

/// The identity of a PHY part: `PHYID1`, and `PHYID2` without the revision bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    /// The name of the part, for a console line.
    pub name: &'static str,
    /// `PHYID1`: bits 3 to 18 of the organisationally unique identifier.
    pub id1: u16,
    /// `PHYID2` without the revision: bits 19 to 24 of the identifier and the model.
    pub id2: u16,
}

impl Identity {
    /// Tells whether the identity registers give this part, with any revision.
    pub const fn matches(&self, id1: u16, id2: u16) -> bool {
        self.id1 == id1 && self.id2 == id2 & !ID2_REVISION
    }
}

/// The Microchip LAN8742A: Microchip (SMSC) OUI, model 0x13 (SPH-LIB-DEV-017).
pub const LAN8742A: Identity = Identity {
    name: "LAN8742A",
    id1: 0x0007,
    id2: 0xC130,
};
/// The Microchip KSZ8091: Micrel OUI, model 0x16 (DS00002298B, tables 4-3 and 4-4;
/// SPH-LIB-DEV-017).
pub const KSZ8091: Identity = Identity {
    name: "KSZ8091",
    id1: 0x0022,
    id2: 0x1560,
};

/// Gives the first part of `accepted` that the identity registers give, or `None`.
pub fn identify(accepted: &[Identity], id1: u16, id2: u16) -> Option<Identity> {
    for part in accepted {
        if part.matches(id1, id2) {
            return Some(*part);
        }
    }
    None
}

/// The abilities that a PHY advertises and that a link partner reports, as in ANAR and ANLPAR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Abilities(u16);

impl Abilities {
    /// 10BASE-T half duplex.
    pub const T10_HALF: Abilities = Abilities(1 << 5);
    /// 10BASE-T full duplex.
    pub const T10_FULL: Abilities = Abilities(1 << 6);
    /// 100BASE-TX half duplex.
    pub const TX100_HALF: Abilities = Abilities(1 << 7);
    /// 100BASE-TX full duplex.
    pub const TX100_FULL: Abilities = Abilities(1 << 8);

    /// Gives the abilities of both `self` and `other`.
    pub const fn and(self, other: Abilities) -> Abilities {
        Abilities(self.0 | other.0)
    }

    /// Gives the ability bits.
    pub const fn bits(self) -> u16 {
        self.0
    }
}

/// The speed and the duplex of a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    /// True for 100 Mbit/s, false for 10 Mbit/s.
    pub fast: bool,
    /// True for full duplex.
    pub full_duplex: bool,
}

/// Gives the link of the highest ability that both ends advertise (IEEE 802.3, annex 28B.3), or
/// `None` when they share none.
pub fn resolve(ours: Abilities, partner: u16) -> Option<Link> {
    let common = ours.0 & partner;
    let order = [
        (Abilities::TX100_FULL, true, true),
        (Abilities::TX100_HALF, true, false),
        (Abilities::T10_FULL, false, true),
        (Abilities::T10_HALF, false, false),
    ];
    for (ability, fast, full_duplex) in order {
        if common & ability.0 != 0 {
            return Some(Link { fast, full_duplex });
        }
    }
    None
}

/// A failure of the PHY core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// The MDIO bus failed.
    Bus(E),
    /// The identity registers give no part that the caller accepts: they hold these values
    /// (SPH-LIB-DEV-016).
    Identity(u16, u16),
    /// The reset did not end within the polls that the caller gives.
    ResetTimeout,
    /// The link partner advertises no ability that the PHY advertises.
    NoCommonAbility,
}

/// What a poll found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Nothing changed.
    None,
    /// The link came up with this speed and duplex.
    Up(Link),
    /// The link went down.
    Down,
}

/// The place of the core in its sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// The reset runs; the number of polls that remain.
    Resetting(u32),
    /// Auto-negotiation runs, or the link is down.
    Negotiating,
    /// The link is up with this speed and duplex.
    Up(Link),
}

/// A PHY at one MDIO address.
pub struct Phy {
    part: Identity,
    address: u8,
    abilities: Abilities,
    reset_polls: u32,
    state: State,
}

impl Phy {
    /// Checks that the PHY at `address` is one of the `accepted` parts (SPH-LIB-DEV-016), then
    /// starts its reset. The reset must end within `reset_polls` calls of [`Phy::poll`];
    /// auto-negotiation then starts with `abilities`. [`Phy::part`] gives the part found.
    ///
    /// # Errors
    ///
    /// [`Error::Identity`] for a PHY that is none of the accepted parts, and [`Error::Bus`] for a
    /// failed MDIO access.
    pub fn start<M: Mdio>(
        mdio: &mut M,
        address: u8,
        accepted: &[Identity],
        abilities: Abilities,
        reset_polls: u32,
    ) -> Result<Phy, Error<M::Error>> {
        let id1 = mdio.read(address, PHYID1).map_err(Error::Bus)?;
        let id2 = mdio.read(address, PHYID2).map_err(Error::Bus)?;
        let Some(part) = identify(accepted, id1, id2) else {
            return Err(Error::Identity(id1, id2));
        };
        mdio.write(address, BMCR, BMCR_RESET).map_err(Error::Bus)?;
        Ok(Phy {
            part,
            address,
            abilities,
            reset_polls,
            state: State::Resetting(reset_polls),
        })
    }

    /// Makes one step of the sequence, and reports a change of the link.
    ///
    /// # Errors
    ///
    /// [`Error::ResetTimeout`] when the reset does not end, [`Error::NoCommonAbility`] when the
    /// link partner shares no ability, and [`Error::Bus`] for a failed MDIO access.
    pub fn poll<M: Mdio>(&mut self, mdio: &mut M) -> Result<Event, Error<M::Error>> {
        match self.state {
            State::Resetting(left) => self.poll_reset(mdio, left),
            State::Negotiating => self.poll_negotiation(mdio),
            State::Up(_) => self.poll_link(mdio),
        }
    }

    /// The link, when it is up.
    pub fn link(&self) -> Option<Link> {
        if let State::Up(link) = self.state {
            return Some(link);
        }
        None
    }

    /// Waits for the reset bit to clear, then writes the advertisement and starts
    /// auto-negotiation.
    fn poll_reset<M: Mdio>(&mut self, mdio: &mut M, left: u32) -> Result<Event, Error<M::Error>> {
        let control = mdio.read(self.address, BMCR).map_err(Error::Bus)?;
        if control & BMCR_RESET != 0 {
            let Some(left) = left.checked_sub(1) else {
                return Err(Error::ResetTimeout);
            };
            self.state = State::Resetting(left);
            return Ok(Event::None);
        }
        let advertisement = self.abilities.0 | SELECTOR_8023;
        mdio.write(self.address, ANAR, advertisement)
            .map_err(Error::Bus)?;
        mdio.write(self.address, BMCR, BMCR_AUTONEG | BMCR_RESTART)
            .map_err(Error::Bus)?;
        self.state = State::Negotiating;
        Ok(Event::None)
    }

    /// Waits for the end of auto-negotiation with the link up, then resolves the link from the
    /// abilities of the partner.
    fn poll_negotiation<M: Mdio>(&mut self, mdio: &mut M) -> Result<Event, Error<M::Error>> {
        let status = read_status(mdio, self.address)?;
        let ready = status & (BMSR_AUTONEG_DONE | BMSR_LINK) == BMSR_AUTONEG_DONE | BMSR_LINK;
        if !ready {
            return Ok(Event::None);
        }
        let partner = mdio.read(self.address, ANLPAR).map_err(Error::Bus)?;
        let Some(link) = resolve(self.abilities, partner) else {
            return Err(Error::NoCommonAbility);
        };
        self.state = State::Up(link);
        Ok(Event::Up(link))
    }

    /// Reports the loss of the link. Auto-negotiation stays on, so the PHY negotiates again when
    /// the partner returns.
    fn poll_link<M: Mdio>(&mut self, mdio: &mut M) -> Result<Event, Error<M::Error>> {
        let status = read_status(mdio, self.address)?;
        if status & BMSR_LINK != 0 {
            return Ok(Event::None);
        }
        self.state = State::Negotiating;
        Ok(Event::Down)
    }

    /// The part that [`Phy::start`] found (SPH-LIB-DEV-016).
    pub fn part(&self) -> Identity {
        self.part
    }

    /// The number of polls that the reset may take.
    pub fn reset_polls(&self) -> u32 {
        self.reset_polls
    }
}

/// Reads BMSR. The link bit latches low, so the read gives a loss of the link since the last read.
fn read_status<M: Mdio>(mdio: &mut M, address: u8) -> Result<u16, Error<M::Error>> {
    mdio.read(address, BMSR).map_err(Error::Bus)
}

#[cfg(kani)]
mod proofs;

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod tests;
