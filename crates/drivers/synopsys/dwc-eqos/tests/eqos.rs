// @relation(SPH-DRV-EQOS-001, SPH-DRV-EQOS-002, SPH-DRV-EQOS-003, SPH-DRV-EQOS-004, SPH-DRV-EQOS-005, SPH-DRV-EQOS-006, SPH-DRV-EQOS-007, SPH-DRV-EQOS-008, SPH-DRV-EQOS-009, SPH-DRV-EQOS-010, SPH-DRV-EQOS-011, SPH-DRV-EQOS-012, SPH-DRV-EQOS-013, SPH-DRV-EQOS-014, SPH-DRV-EQOS-015, SPH-DRV-EQOS-016, SPH-DRV-EQOS-017, SPH-PORT-039, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the Ethernet QoS driver against a model of the MAC and of its DMA over a byte array.
//! The model records each register write, each descriptor word write and each barrier in order,
//! so that a test checks the order of the hand-over. The model holds the feature registers of one
//! of two configurations of the IP: the STM32H753 (RM0433) and the S32K358 (S32K3 reference manual,
//! section 76.17.1, and the values that an S32K358 reads).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_dwc_eqos::registers::*;
use hs_sophron_dwc_eqos::*;
use hs_sophron_net::{FrameDevice, MAX_FRAME, Receive, Transmit};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// The bus address of the DMA buffer of the tests.
const BASE: u32 = 0x2400_0000;
const CONFIG: Config = Config {
    bus_hz: 240_000_000,
    mac: [0x02, 0x00, 0x00, 0x4E, 0x45, 0x4D],
    link: Link {
        fast: true,
        full_duplex: true,
    },
};

/// The words of `MAC_HW_Feature0` to `MAC_HW_Feature2` of one configuration of the IP.
#[derive(Clone, Copy, Debug)]
struct Profile {
    name: &'static str,
    words: [u32; 3],
}

/// The STM32H753: no gigabit support, one queue each way, FIFOs of 2048 bytes.
const STM32H753: Profile = Profile {
    name: "STM32H753",
    words: [0x0A0D_73F5, 0x1104_1904, 0x4100_0000],
};
/// The S32K358: gigabit support, three queues each way, FIFOs of 16384 bytes.
const S32K358: Profile = Profile {
    name: "S32K358",
    words: [0x0E09_5337, 0x431B_29E7, 0x0408_2082],
};
const PROFILES: [Profile; 2] = [STM32H753, S32K358];

/// One step that the driver takes, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    Register(u32, u32),
    Word(u32, u32),
    Barrier,
}

/// The state that the model of the MAC and the model of the DMA buffer share.
struct Shared {
    memory: Vec<u8>,
    registers: BTreeMap<u32, u32>,
    steps: Vec<Step>,
    /// The number of reads of DMAMR before SWR clears; `None` for a reset that never ends.
    reset_reads: Option<u32>,
    /// The number of reads of MACMDIOAR before MB clears; `None` for an MDIO that never ends.
    mdio_reads: Option<u32>,
    /// The value of each PHY register, by PHY address and register address.
    phy: BTreeMap<(u32, u32), u16>,
    /// The descriptor that the transmit DMA reads next, and that the receive DMA writes next.
    tx_next: usize,
    rx_next: usize,
    /// The frames that the transmit DMA sent.
    sent: Vec<Vec<u8>>,
}

type State = Rc<RefCell<Shared>>;

impl Shared {
    fn word(&self, address: u32) -> u32 {
        let offset = (address - BASE) as usize;
        u32::from_le_bytes(self.memory[offset..offset + 4].try_into().unwrap())
    }

    fn set_word(&mut self, address: u32, value: u32) {
        let offset = (address - BASE) as usize;
        self.memory[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn register(&self, offset: u32) -> u32 {
        self.registers.get(&offset).copied().unwrap_or(0)
    }

    /// Reads a register whose `busy` bit clears after the number of reads in `counter`, or never
    /// for a counter of `None`.
    fn busy_read(
        &mut self,
        offset: u32,
        busy: u32,
        counter: fn(&mut Shared) -> &mut Option<u32>,
    ) -> u32 {
        let value = self.register(offset);
        let left = *counter(self);
        let cleared = match left {
            Some(0) => value & !busy,
            Some(reads) => {
                *counter(self) = Some(reads - 1);
                value
            }
            None => value,
        };
        self.registers.insert(offset, cleared);
        cleared
    }

    /// The transmit DMA: it takes each descriptor that it owns below the tail pointer, sends its
    /// frame and closes it.
    fn run_tx(&mut self) {
        let list = self.register(DMACTXDLAR);
        let count = self.register(DMACTXRLR) as usize + 1;
        let tail = self.register(DMACTXDTPR);
        for _ in 0..count {
            let descriptor = list + 16 * self.tx_next as u32;
            if descriptor == tail {
                return;
            }
            let status = self.word(descriptor + 12);
            if status & DES3_OWN == 0 {
                return;
            }
            let buffer = self.word(descriptor);
            let len = (self.word(descriptor + 8) & TDES_LENGTH) as usize;
            let offset = (buffer - BASE) as usize;
            self.sent.push(self.memory[offset..offset + len].to_vec());
            self.set_word(descriptor + 12, status & !DES3_OWN);
            self.tx_next = (self.tx_next + 1) % count;
        }
    }

    /// The receive DMA: it writes `frame` into the next descriptor when it owns it, with `status`
    /// added to the write-back word. Gives false when the DMA owns no free descriptor.
    fn receive(&mut self, frame: &[u8], status: u32) -> bool {
        let list = self.register(DMACRXDLAR);
        let count = self.register(DMACRXRLR) as usize + 1;
        let descriptor = list + 16 * self.rx_next as u32;
        let word = self.word(descriptor + 12);
        if word & DES3_OWN == 0 {
            return false;
        }
        let buffer = self.word(descriptor);
        let offset = (buffer - BASE) as usize;
        self.memory[offset..offset + frame.len()].copy_from_slice(frame);
        self.set_word(descriptor + 12, status | frame.len() as u32);
        self.rx_next = (self.rx_next + 1) % count;
        true
    }
}

/// The model of the registers of the MAC.
struct Mac(State);

impl Registers for Mac {
    fn read(&mut self, offset: u32) -> u32 {
        let mut shared = self.0.borrow_mut();
        match offset {
            DMAMR => shared.busy_read(DMAMR, DMAMR_SWR, |shared| &mut shared.reset_reads),
            MACMDIOAR => shared.busy_read(MACMDIOAR, MDIOAR_MB, |shared| &mut shared.mdio_reads),
            _ => shared.register(offset),
        }
    }

    fn write(&mut self, offset: u32, value: u32) {
        let mut shared = self.0.borrow_mut();
        shared.steps.push(Step::Register(offset, value));
        if offset == DMACSR {
            let left = shared.register(DMACSR) & !value;
            shared.registers.insert(DMACSR, left);
            return;
        }
        shared.registers.insert(offset, value);
        if offset == MACMDIOAR && value & MDIOAR_MB != 0 {
            let phy = (value >> MDIOAR_PA_SHIFT) & 0x1F;
            let register = (value >> MDIOAR_RDA_SHIFT) & 0x1F;
            if value & MDIOAR_GOC_READ == MDIOAR_GOC_READ {
                let data = shared.phy.get(&(phy, register)).copied().unwrap_or(0xFFFF);
                shared.registers.insert(MACMDIODR, u32::from(data));
            } else {
                let data = shared.register(MACMDIODR) as u16;
                shared.phy.insert((phy, register), data);
            }
        }
        if offset == DMACTXDTPR {
            shared.run_tx();
        }
    }
}

/// The model of the DMA buffer, or of a part of it.
struct Memory {
    state: State,
    start: usize,
    len: usize,
}

impl DmaMemory for Memory {
    fn address(&self) -> u32 {
        BASE + self.start as u32
    }

    fn len(&self) -> usize {
        self.len
    }

    fn read_word(&mut self, offset: usize) -> Option<u32> {
        if !offset.is_multiple_of(4) || offset + 4 > self.len {
            return None;
        }
        Some(self.state.borrow().word(self.address() + offset as u32))
    }

    fn write_word(&mut self, offset: usize, value: u32) -> bool {
        if !offset.is_multiple_of(4) || offset + 4 > self.len {
            return false;
        }
        let address = self.address() + offset as u32;
        let mut shared = self.state.borrow_mut();
        shared.set_word(address, value);
        shared.steps.push(Step::Word(address, value));
        true
    }

    fn with_bytes<V, F: FnOnce(&mut [u8]) -> V>(
        &mut self,
        offset: usize,
        len: usize,
        f: F,
    ) -> Result<V, F> {
        if offset + len > self.len {
            return Err(f);
        }
        let start = self.start + offset;
        let mut shared = self.state.borrow_mut();
        Ok(f(&mut shared.memory[start..start + len]))
    }

    fn with_frame<V, F: FnOnce(&[u8]) -> V>(
        &mut self,
        offset: usize,
        len: usize,
        f: F,
    ) -> Result<V, F> {
        if offset + len > self.len {
            return Err(f);
        }
        let start = self.start + offset;
        let shared = self.state.borrow();
        Ok(f(&shared.memory[start..start + len]))
    }

    fn barrier(&mut self) {
        self.state.borrow_mut().steps.push(Step::Barrier);
    }

    fn split_at(self, offset: usize) -> Result<(Memory, Memory), Memory> {
        if !offset.is_multiple_of(4) || offset > self.len {
            return Err(self);
        }
        let second = Memory {
            state: self.state.clone(),
            start: self.start + offset,
            len: self.len - offset,
        };
        let first = Memory {
            state: self.state,
            start: self.start,
            len: offset,
        };
        Ok((first, second))
    }
}

fn state(reset_reads: Option<u32>) -> State {
    state_of(STM32H753, reset_reads)
}

/// A model with the feature registers of `profile`.
fn state_of(profile: Profile, reset_reads: Option<u32>) -> State {
    let [feature0, feature1, feature2] = profile.words;
    let registers = BTreeMap::from([
        (MAC_HW_FEATURE0, feature0),
        (MAC_HW_FEATURE1, feature1),
        (MAC_HW_FEATURE2, feature2),
    ]);
    Rc::new(RefCell::new(Shared {
        memory: vec![0xEE; 16384],
        registers,
        steps: Vec::new(),
        reset_reads,
        mdio_reads: Some(2),
        phy: BTreeMap::new(),
        tx_next: 0,
        rx_next: 0,
        sent: Vec::new(),
    }))
}

fn memory(state: &State, len: usize) -> Memory {
    Memory {
        state: state.clone(),
        start: 0,
        len,
    }
}

/// A started driver over a model, with the model state.
fn started() -> (Eqos<Mac, Memory>, State) {
    let state = state(Some(3));
    let eqos = Eqos::new(Mac(state.clone()), memory(&state, 16384), CONFIG).expect("started");
    state.borrow_mut().steps.clear();
    (eqos, state)
}

fn register_writes(state: &State) -> Vec<(u32, u32)> {
    state
        .borrow()
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Register(offset, value) => Some((*offset, *value)),
            _ => None,
        })
        .collect()
}

fn last_write(state: &State, offset: u32) -> Option<u32> {
    register_writes(state)
        .iter()
        .rev()
        .find(|(register, _)| *register == offset)
        .map(|(_, value)| *value)
}

/// Sends one frame of `len` bytes, each byte `fill`, and commits it.
fn send(eqos: &mut Eqos<Mac, Memory>, len: usize, fill: u8) -> bool {
    let (_, tx) = eqos.parts();
    let sent = tx.send(len, |buffer| buffer.fill(fill)).is_ok();
    eqos.commit();
    sent
}

/// Takes the next received frame, and commits its descriptor.
fn take(eqos: &mut Eqos<Mac, Memory>) -> Option<Vec<u8>> {
    let (rx, _) = eqos.parts();
    let frame = rx.receive(|bytes| bytes.to_vec()).ok();
    eqos.commit();
    frame
}

/// @relation(SPH-DRV-EQOS-001, scope=function, role=Verifies)
#[test]
fn the_start_resets_then_sets_the_mac_mtl_and_dma_in_order() {
    let state = state(Some(3));
    let _eqos = Eqos::new(Mac(state.clone()), memory(&state, 16384), CONFIG).expect("started");
    let writes = register_writes(&state);
    let order: Vec<u32> = writes.iter().map(|(offset, _)| *offset).collect();
    let position = |offset: u32| order.iter().position(|&o| o == offset).unwrap();
    assert_eq!(writes[0], (DMAMR, DMAMR_SWR), "the software reset first");
    assert!(position(DMASBMR) < position(DMACTXDLAR));
    assert!(position(DMACRXCR) < position(DMACRXDLAR));
    assert!(position(DMACRXRLR) < position(DMACRXDTPR));
    assert!(position(DMACRXDTPR) < position(DMACIER));
    assert!(order.iter().rposition(|&o| o == MACCR).unwrap() > position(DMACIER));
    assert!(position(MACA0HR) < position(MACA0LR), "the high word first");
    assert_eq!(last_write(&state, MACA0LR), Some(0x4E00_0002));
    assert_eq!(last_write(&state, MACA0HR), Some(0x4D45));
}

/// @relation(SPH-DRV-EQOS-004, SPH-DRV-EQOS-005, scope=function, role=Verifies)
#[test]
fn the_start_obeys_the_errata_settings() {
    let state = state(Some(3));
    let _eqos = Eqos::new(Mac(state.clone()), memory(&state, 16384), CONFIG).expect("started");
    let dmamr = last_write(&state, DMAMR).unwrap();
    assert_eq!(dmamr & DMAMR_DA, DMAMR_DA, "fixed priority");
    assert_eq!(dmamr & DMAMR_TXPR, 0, "receive first");
    let tsf = last_write(&state, MTLTXQOMR).unwrap() & MTLTXQOMR_TSF;
    let rsf = last_write(&state, MTLRXQOMR).unwrap() & MTLRXQOMR_RSF;
    assert_eq!(
        (tsf, rsf),
        (MTLTXQOMR_TSF, MTLRXQOMR_RSF),
        "store and forward"
    );
    let arp = register_writes(&state)
        .iter()
        .any(|(offset, value)| *offset == MACCR && value & MACCR_ARPEN != 0);
    assert!(!arp, "no ARP offload");
}

/// @relation(SPH-DRV-EQOS-001, scope=function, role=Verifies)
#[test]
fn the_start_runs_the_mac_and_both_dma_channels() {
    let state = state(Some(3));
    let _eqos = Eqos::new(Mac(state.clone()), memory(&state, 16384), CONFIG).expect("started");
    let maccr = last_write(&state, MACCR).unwrap();
    assert_eq!(maccr & (MACCR_TE | MACCR_RE), MACCR_TE | MACCR_RE);
    assert_eq!(
        last_write(&state, DMACTXCR).unwrap() & DMACTXCR_ST,
        DMACTXCR_ST
    );
    let rxcr = last_write(&state, DMACRXCR).unwrap();
    assert_eq!(rxcr & DMACRXCR_SR, DMACRXCR_SR);
    assert_eq!((rxcr >> DMACRXCR_RBSZ_SHIFT) & 0x3FFF, FRAME_BUFFER as u32);
}

/// @relation(SPH-DRV-EQOS-002, scope=function, role=Verifies)
#[test]
fn the_rings_and_each_buffer_address_lie_in_the_dma_buffer() {
    let state = state(Some(0));
    let _eqos = Eqos::new(Mac(state.clone()), memory(&state, BUFFER_BYTES), CONFIG).unwrap();
    let shared = state.borrow();
    let end = BASE + BUFFER_BYTES as u32;
    let rx_list = shared.register(DMACRXDLAR);
    let tx_list = shared.register(DMACTXDLAR);
    assert_eq!(rx_list, BASE);
    assert_eq!(tx_list, BASE + RX_BYTES as u32);
    assert_eq!(shared.register(DMACRXRLR), RX_DESCRIPTORS as u32 - 1);
    assert_eq!(shared.register(DMACTXRLR), TX_DESCRIPTORS as u32 - 1);
    let first = rx_list + 16 * RX_DESCRIPTORS as u32;
    let inside = (0..RX_DESCRIPTORS as u32).all(|index| {
        let buffer = shared.word(rx_list + 16 * index);
        let owned = shared.word(rx_list + 16 * index + 12) & DES3_OWN != 0;
        owned && buffer >= first && buffer + FRAME_BUFFER as u32 <= end
    });
    assert!(
        inside,
        "each buffer after the ring, inside the DMA buffer, owned by the DMA"
    );
    assert_eq!(
        shared.register(DMACRXDTPR),
        rx_list + 16 * RX_DESCRIPTORS as u32,
        "the receive tail after the ring: each descriptor to the DMA"
    );
    assert_eq!(
        shared.register(DMACTXDTPR),
        tx_list,
        "no transmit descriptor"
    );
}

/// @relation(SPH-DRV-EQOS-002, scope=function, role=Verifies)
#[test]
fn a_buffer_that_is_too_small_or_misaligned_is_refused() {
    let state = state(Some(0));
    let result = Eqos::new(Mac(state.clone()), memory(&state, BUFFER_BYTES - 4), CONFIG);
    assert_eq!(result.err(), Some(Error::Buffer));
    let misaligned = Memory {
        state: state.clone(),
        start: 2,
        len: BUFFER_BYTES,
    };
    let result = Eqos::new(Mac(state.clone()), misaligned, CONFIG);
    assert_eq!(result.err(), Some(Error::Buffer));
}

/// @relation(SPH-DRV-EQOS-016, scope=function, role=Verifies)
#[test]
fn a_buffer_on_4_bytes_and_not_on_8_bytes_is_refused() {
    let state = state(Some(0));
    let on_four = Memory {
        state: state.clone(),
        start: 4,
        len: BUFFER_BYTES,
    };
    let result = Eqos::new(Mac(state.clone()), on_four, CONFIG);
    assert_eq!(result.err(), Some(Error::Buffer));
    let on_eight = Memory {
        state: state.clone(),
        start: 8,
        len: BUFFER_BYTES,
    };
    assert!(Eqos::new(Mac(state.clone()), on_eight, CONFIG).is_ok());
}

/// @relation(SPH-DRV-EQOS-003, SPH-DRV-EQOS-009, scope=function, role=Verifies)
#[test]
fn a_frame_is_sent_with_own_last_and_a_barrier_before_the_tail_pointer() {
    let (mut eqos, state) = started();
    assert!(send(&mut eqos, 60, 0xA5));
    let steps = state.borrow().steps.clone();
    let tx_list = state.borrow().register(DMACTXDLAR);
    let own = steps
        .iter()
        .position(|step| *step == Step::Word(tx_list + 12, DES3_OWN | DES3_FD | DES3_LD | 60))
        .expect("the OWN word");
    for word in 0..3 {
        let other = steps
            .iter()
            .position(
                |step| matches!(step, Step::Word(address, _) if *address == tx_list + 4 * word),
            )
            .expect("each other word");
        assert!(other < own, "word {word} before OWN");
    }
    let barrier = steps
        .iter()
        .position(|step| *step == Step::Barrier)
        .unwrap();
    let tail = steps
        .iter()
        .position(|step| matches!(step, Step::Register(DMACTXDTPR, _)))
        .unwrap();
    assert!(own < barrier && barrier < tail, "{steps:x?}");
    assert_eq!(state.borrow().sent, vec![vec![0xA5; 60]]);
}

/// @relation(SPH-DRV-EQOS-003, scope=function, role=Verifies)
#[test]
fn the_tail_pointer_is_an_absolute_address_and_the_ring_wraps() {
    let (mut eqos, state) = started();
    let tx_list = state.borrow().register(DMACTXDLAR);
    for round in 0..(2 * TX_DESCRIPTORS) {
        assert!(send(&mut eqos, 64 + round, round as u8), "frame {round}");
        let expected = if (round + 1) % TX_DESCRIPTORS == 0 {
            tx_list + 16 * TX_DESCRIPTORS as u32
        } else {
            tx_list + 16 * ((round + 1) % TX_DESCRIPTORS) as u32
        };
        assert_eq!(
            last_write(&state, DMACTXDTPR),
            Some(expected),
            "frame {round}"
        );
    }
    let sent = state.borrow().sent.clone();
    assert_eq!(sent.len(), 2 * TX_DESCRIPTORS);
    for (round, frame) in sent.iter().enumerate() {
        assert_eq!(frame, &vec![round as u8; 64 + round]);
    }
}

/// @relation(SPH-DRV-EQOS-009, scope=function, role=Verifies)
#[test]
fn a_full_transmit_ring_takes_no_frame_until_the_dma_closes_one() {
    let (mut eqos, state) = started();
    let (_, tx) = eqos.parts();
    for _ in 0..TX_DESCRIPTORS {
        assert!(tx.send(60, |buffer| buffer.fill(1)).is_ok());
    }
    assert!(!tx.can_send(), "each descriptor waits for its tail pointer");
    assert!(tx.send(60, |_| ()).is_err());
    assert!(tx.send(MAX_FRAME + 1, |_| ()).is_err());
    eqos.commit();
    assert_eq!(state.borrow().sent.len(), TX_DESCRIPTORS);
    let (_, tx) = eqos.parts();
    assert!(tx.can_send());
}

/// @relation(SPH-DRV-EQOS-003, SPH-DRV-EQOS-009, scope=function, role=Verifies)
#[test]
fn a_received_frame_is_lent_then_returned_with_own_last_and_a_barrier() {
    let (mut eqos, state) = started();
    assert!(take(&mut eqos).is_none(), "the DMA owns each descriptor");
    assert!(
        state
            .borrow_mut()
            .receive(b"0123456789abcdef", DES3_FD | DES3_LD)
    );
    state.borrow_mut().steps.clear();
    assert_eq!(take(&mut eqos), Some(b"0123456789abcdef".to_vec()));
    let steps = state.borrow().steps.clone();
    let rx_list = state.borrow().register(DMACRXDLAR);
    let own = steps
        .iter()
        .position(|step| matches!(step, Step::Word(address, value) if *address == rx_list + 12 && value & DES3_OWN != 0))
        .expect("the OWN word");
    let buffer = steps
        .iter()
        .position(|step| matches!(step, Step::Word(address, _) if *address == rx_list))
        .unwrap();
    let barriers: Vec<usize> = steps
        .iter()
        .enumerate()
        .filter(|(_, step)| **step == Step::Barrier)
        .map(|(index, _)| index)
        .collect();
    let tail = steps
        .iter()
        .position(|step| matches!(step, Step::Register(DMACRXDTPR, _)))
        .unwrap();
    assert!(buffer < own, "{steps:x?}");
    assert!(
        barriers
            .iter()
            .any(|&barrier| own < barrier && barrier < tail)
    );
    assert_eq!(last_write(&state, DMACRXDTPR), Some(rx_list + 16));
}

/// @relation(SPH-DRV-EQOS-007, scope=function, role=Verifies)
#[test]
fn a_frame_with_an_error_or_in_two_descriptors_is_dropped_and_returned() {
    let (mut eqos, state) = started();
    let cases = [
        DES3_FD | DES3_LD | RDES3_ES,
        DES3_FD,
        DES3_LD,
        DES3_FD | DES3_LD | DES3_CTXT,
    ];
    for status in cases {
        assert!(state.borrow_mut().receive(b"bad frame", status));
    }
    assert!(state.borrow_mut().receive(b"good frame", DES3_FD | DES3_LD));
    assert_eq!(take(&mut eqos), Some(b"good frame".to_vec()));
    assert_eq!(eqos.rx().dropped(), cases.len() as u32);
    let rx_list = state.borrow().register(DMACRXDLAR);
    for index in 0..=cases.len() as u32 {
        let word = state.borrow().word(rx_list + 16 * index + 12);
        assert_eq!(word & DES3_OWN, DES3_OWN, "descriptor {index} returned");
    }
}

/// @relation(SPH-DRV-EQOS-007, scope=function, role=Verifies)
#[test]
fn the_receive_ring_wraps_and_a_stopped_dma_restarts_at_the_tail_pointer() {
    let (mut eqos, state) = started();
    for frame in 0..RX_DESCRIPTORS {
        assert!(
            state
                .borrow_mut()
                .receive(&[frame as u8; 20], DES3_FD | DES3_LD)
        );
    }
    assert!(
        !state.borrow_mut().receive(&[0xFF; 20], DES3_FD | DES3_LD),
        "the ring is full"
    );
    state
        .borrow_mut()
        .registers
        .insert(DMACSR, DMA_RBU | DMA_AIS);
    let events = eqos.service().expect("no bus error");
    assert!(events.receive_stopped);
    assert_eq!(state.borrow().register(DMACSR), 0, "the flags are cleared");
    let frames: Vec<Option<Vec<u8>>> = (0..RX_DESCRIPTORS).map(|_| take(&mut eqos)).collect();
    let expected: Vec<Option<Vec<u8>>> = (0..RX_DESCRIPTORS)
        .map(|frame| Some(vec![frame as u8; 20]))
        .collect();
    assert_eq!(frames, expected);
    let rx_list = state.borrow().register(DMACRXDLAR);
    assert_eq!(
        last_write(&state, DMACRXDTPR),
        Some(rx_list + 16 * RX_DESCRIPTORS as u32)
    );
    assert!(
        state.borrow_mut().receive(&[0x42; 20], DES3_FD | DES3_LD),
        "free again"
    );
    assert_eq!(take(&mut eqos), Some(vec![0x42; 20]));
}

/// @relation(SPH-DRV-EQOS-008, scope=function, role=Verifies)
#[test]
fn a_fatal_bus_error_is_reported_and_stops_each_path() {
    let (mut eqos, state) = started();
    assert!(state.borrow_mut().receive(b"frame", DES3_FD | DES3_LD));
    state
        .borrow_mut()
        .registers
        .insert(DMACSR, DMA_FBE | DMA_AIS);
    assert_eq!(eqos.service(), Err(Error::FatalBusError));
    assert_eq!(eqos.service(), Err(Error::FatalBusError), "it stays");
    let (rx, tx) = eqos.parts();
    assert!(!rx.has_frame());
    assert!(!tx.can_send());
    assert!(tx.send(60, |_| ()).is_err());
}

/// @relation(SPH-DRV-EQOS-006, SPH-PORT-039, scope=function, role=Verifies)
#[test]
fn a_reset_that_does_not_end_is_an_error() {
    let state = state(None);
    let result = Eqos::new(Mac(state.clone()), memory(&state, 16384), CONFIG);
    assert_eq!(result.err(), Some(Error::ResetTimeout));
}

/// @relation(SPH-DRV-EQOS-006, SPH-DRV-EQOS-010, SPH-PORT-039, scope=function, role=Verifies)
#[test]
fn an_mdio_operation_that_does_not_end_is_an_error() {
    let (mut eqos, state) = started();
    state.borrow_mut().mdio_reads = None;
    state.borrow_mut().registers.insert(MACMDIOAR, MDIOAR_MB);
    assert_eq!(eqos.mdio_read(0, 2), Err(Error::MdioTimeout));
    assert_eq!(eqos.mdio_write(0, 0, 0x8000), Err(Error::MdioTimeout));
}

/// @relation(SPH-DRV-EQOS-010, scope=function, role=Verifies)
#[test]
fn mdio_reads_and_writes_a_register_of_the_phy_at_its_address() {
    let (mut eqos, state) = started();
    state.borrow_mut().phy.insert((0, 2), 0x0007);
    assert_eq!(eqos.mdio_read(0, 2), Ok(0x0007));
    let command = last_write(&state, MACMDIOAR).unwrap();
    assert_eq!((command >> MDIOAR_CR_SHIFT) & 0xF, 0b0100, "HCLK / 102");
    assert_eq!(command & MDIOAR_GOC_READ, MDIOAR_GOC_READ);
    state.borrow_mut().mdio_reads = Some(1);
    assert_eq!(eqos.mdio_write(3, 4, 0x0181), Ok(()));
    assert_eq!(state.borrow().phy.get(&(3, 4)), Some(&0x0181));
    assert_eq!(eqos.mdio_read(32, 0), Err(Error::MdioAddress));
    assert_eq!(eqos.mdio_write(0, 32, 0), Err(Error::MdioAddress));
}

/// @relation(SPH-DRV-EQOS-010, scope=function, role=Verifies)
#[test]
fn the_mdc_divider_keeps_mdc_below_2_5_mhz() {
    let divisors = [
        (0b0000, 42),
        (0b0001, 62),
        (0b0010, 16),
        (0b0011, 26),
        (0b0100, 102),
        (0b0101, 124),
    ];
    for bus_hz in (20_000_000..=300_000_000).step_by(5_000_000) {
        let value = mdc_divider(bus_hz).expect("in a range");
        let divisor = divisors.iter().find(|(code, _)| *code == value).unwrap().1;
        assert!(bus_hz / divisor <= 2_500_000, "{bus_hz}");
    }
    assert_eq!(mdc_divider(240_000_000), Some(0b0100));
    assert_eq!(mdc_divider(19_000_000), None);
    assert_eq!(mdc_divider(301_000_000), None);
    let state = state(Some(0));
    let slow = Config {
        bus_hz: 1_000_000,
        ..CONFIG
    };
    let result = Eqos::new(Mac(state.clone()), memory(&state, 16384), slow);
    assert_eq!(result.err(), Some(Error::BusClock));
}

/// @relation(SPH-DRV-EQOS-001, scope=function, role=Verifies)
#[test]
fn the_link_sets_the_speed_and_the_duplex_of_the_mac() {
    let (mut eqos, state) = started();
    eqos.set_link(Link {
        fast: false,
        full_duplex: false,
    });
    let maccr = last_write(&state, MACCR).unwrap();
    assert_eq!(maccr & (MACCR_FES | MACCR_DM), 0);
    assert_eq!(maccr & (MACCR_TE | MACCR_RE), MACCR_TE | MACCR_RE);
    eqos.set_link(Link {
        fast: true,
        full_duplex: true,
    });
    let maccr = last_write(&state, MACCR).unwrap();
    assert_eq!(maccr & (MACCR_FES | MACCR_DM), MACCR_FES | MACCR_DM);
}

/// @relation(SPH-DRV-EQOS-003, scope=function, role=Verifies)
#[test]
fn a_commit_with_nothing_new_writes_no_tail_pointer() {
    let (mut eqos, state) = started();
    eqos.commit();
    assert!(state.borrow().steps.is_empty());
}

/// @relation(SPH-DRV-EQOS-001, scope=function, role=Verifies)
#[test]
fn the_service_reports_a_sent_and_a_received_frame_and_clears_their_flags() {
    let (mut eqos, state) = started();
    state
        .borrow_mut()
        .registers
        .insert(DMACSR, DMA_TI | DMA_RI | DMA_NIS);
    let events = eqos.service().unwrap();
    assert!(events.sent && events.received && !events.receive_stopped);
    assert_eq!(last_write(&state, DMACSR), Some(DMA_TI | DMA_RI | DMA_NIS));
    assert_eq!(state.borrow().register(DMACSR), 0);
}

/// Starts a driver over a model of `profile`, and gives the model state.
fn started_on(profile: Profile, config: Config) -> State {
    let state = state_of(profile, Some(3));
    let _eqos = Eqos::new(Mac(state.clone()), memory(&state, 16384), config).expect(profile.name);
    state
}

/// @relation(SPH-DRV-EQOS-011, scope=function, role=Verifies)
#[test]
fn the_feature_registers_give_the_configuration_of_each_ip() {
    let [a, b, c] = STM32H753.words;
    assert_eq!(
        Features::from_words(a, b, c),
        Features {
            gigabit: false,
            tx_queues: 1,
            rx_queues: 1,
            tx_fifo: 2048,
            rx_fifo: 2048,
        }
    );
    let [a, b, c] = S32K358.words;
    assert_eq!(
        Features::from_words(a, b, c),
        Features {
            gigabit: true,
            tx_queues: 3,
            rx_queues: 3,
            tx_fifo: 16384,
            rx_fifo: 16384,
        }
    );
    for profile in PROFILES {
        let state = state_of(profile, Some(0));
        let eqos = Eqos::new(Mac(state.clone()), memory(&state, 16384), CONFIG).expect("started");
        let [a, b, c] = profile.words;
        assert_eq!(
            eqos.features(),
            Features::from_words(a, b, c),
            "{}",
            profile.name
        );
        let writes = register_writes(&state);
        let order: Vec<u32> = writes.iter().map(|(offset, _)| *offset).collect();
        assert_eq!(
            order[0], DMAMR,
            "the reset comes before the read of the features"
        );
    }
}

/// @relation(SPH-DRV-EQOS-012, scope=function, role=Verifies)
#[test]
fn the_port_select_is_set_only_on_a_mac_with_gigabit_support() {
    for (profile, expected) in [(STM32H753, 0), (S32K358, MACCR_PS)] {
        let state = started_on(profile, CONFIG);
        let writes = register_writes(&state);
        for (offset, value) in writes {
            if offset == MACCR {
                assert_eq!(value & MACCR_PS, expected, "{}: {value:#x}", profile.name);
            }
        }
    }
    let state = state_of(S32K358, Some(0));
    let mut eqos = Eqos::new(Mac(state.clone()), memory(&state, 16384), CONFIG).unwrap();
    eqos.set_link(Link {
        fast: false,
        full_duplex: false,
    });
    assert_eq!(
        last_write(&state, MACCR).unwrap() & MACCR_PS,
        MACCR_PS,
        "the link keeps PS"
    );
}

/// @relation(SPH-DRV-EQOS-013, scope=function, role=Verifies)
#[test]
fn queue_0_keeps_its_read_only_fields_on_a_mac_with_one_queue() {
    let state = started_on(STM32H753, CONFIG);
    assert_eq!(last_write(&state, MTLTXQOMR), Some(MTLTXQOMR_TSF));
    assert_eq!(last_write(&state, MTLRXQOMR), Some(MTLRXQOMR_RSF));
    assert_eq!(
        last_write(&state, MAC_RXQ_CTRL0),
        None,
        "the register does not exist"
    );
}

/// @relation(SPH-DRV-EQOS-013, scope=function, role=Verifies)
#[test]
fn queue_0_is_enabled_and_given_the_whole_fifo_on_a_mac_with_three_queues() {
    let state = started_on(S32K358, CONFIG);
    let tx = last_write(&state, MTLTXQOMR).unwrap();
    assert_eq!(tx & MTLTXQOMR_TSF, MTLTXQOMR_TSF);
    assert_eq!(tx & (0b11 << 2), MTLTXQOMR_TXQEN_ENABLED, "TXQEN = 0b10");
    assert_eq!(
        (tx >> MTLTXQOMR_TQS_SHIFT) & QUEUE_SIZE_MASK,
        63,
        "16384 bytes"
    );
    let rx = last_write(&state, MTLRXQOMR).unwrap();
    assert_eq!(rx & MTLRXQOMR_RSF, MTLRXQOMR_RSF);
    assert_eq!(
        (rx >> MTLRXQOMR_RQS_SHIFT) & QUEUE_SIZE_MASK,
        63,
        "16384 bytes"
    );
    assert_eq!(last_write(&state, MAC_RXQ_CTRL0), Some(RXQ0EN_GENERIC));
    let writes = register_writes(&state);
    let position = |offset: u32| writes.iter().position(|(o, _)| *o == offset).unwrap();
    assert!(
        position(MAC_RXQ_CTRL0) < position(DMACRXCR),
        "the queue before the DMA runs"
    );
}

/// @relation(SPH-DRV-EQOS-013, scope=function, role=Verifies)
#[test]
fn a_fifo_that_the_queue_size_cannot_hold_is_refused() {
    let profile = Profile {
        name: "a 32 KiB receive FIFO with three queues",
        words: [0x0E09_5337, 0x431B_29E8, 0x0408_2082],
    };
    let state = state_of(profile, Some(0));
    let result = Eqos::new(Mac(state.clone()), memory(&state, 16384), CONFIG);
    assert_eq!(result.err(), Some(Error::Features));
}

/// @relation(SPH-DRV-EQOS-014, scope=function, role=Verifies)
#[test]
fn the_dma_uses_fixed_address_aligned_bursts_on_each_ip() {
    for profile in PROFILES {
        let state = started_on(profile, CONFIG);
        assert_eq!(
            last_write(&state, DMASBMR),
            Some(DMASBMR_FB | DMASBMR_AAL),
            "{}",
            profile.name
        );
    }
}

/// @relation(SPH-DRV-EQOS-015, scope=function, role=Verifies)
#[test]
fn each_counter_interrupt_is_masked_on_each_ip() {
    for profile in PROFILES {
        let state = started_on(profile, CONFIG);
        assert_eq!(
            last_write(&state, MMC_RX_INTERRUPT_MASK),
            Some(u32::MAX),
            "{}",
            profile.name
        );
        assert_eq!(
            last_write(&state, MMC_TX_INTERRUPT_MASK),
            Some(u32::MAX),
            "{}",
            profile.name
        );
    }
}

/// @relation(SPH-DRV-EQOS-017, scope=function, role=Verifies)
#[test]
fn the_mac_starts_with_the_link_of_the_configuration() {
    let cases = [(true, true), (true, false), (false, true), (false, false)];
    for profile in PROFILES {
        for (fast, full_duplex) in cases {
            let config = Config {
                link: Link { fast, full_duplex },
                ..CONFIG
            };
            let state = started_on(profile, config);
            let maccr = last_write(&state, MACCR).unwrap();
            assert_eq!(maccr & MACCR_FES != 0, fast, "{}", profile.name);
            assert_eq!(maccr & MACCR_DM != 0, full_duplex, "{}", profile.name);
        }
    }
}
