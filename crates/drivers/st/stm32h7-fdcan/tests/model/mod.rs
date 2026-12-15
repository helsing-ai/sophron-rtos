// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A model of the FDCAN block of the STM32H7 for the host tests: two controllers and the message RAM.
//!
//! The model follows RM0433 chapter 56:
//!
//! - CCCR: CCE changes only while INIT is 1, and INIT = 0 clears CCE. TEST, MON, FDOE, BRSE, DAR,
//!   ASM, PXHD, EFBI, TXP and NISO take a write only while INIT and CCE are 1; TEST and MON can be
//!   cleared at any time, and TEST = 0 resets FDCAN_TEST (section 56.4.1).
//! - The protected registers take a write only while INIT and CCE are 1 (section 56.5).
//! - Setting CCE resets RXF0S, TXFQS, TXBRP and TXBTO (section 56.4.1).
//! - TXBAR takes a write only while CCE is 0. A frame goes out when INIT is 0; in internal loopback it
//!   comes back through the acceptance filters and the bus sees nothing (section 56.4.1, test modes).
//! - The acceptance filters, the global filter, Rx FIFO 0 in blocking mode and its acknowledge
//!   (sections 56.4.3, 56.4.4, 56.4.19 to 56.4.23).
//! - IR flags clear on a write of 1; a read of PSR sets LEC and DLEC to 7; a read of ECR clears CEL
//!   (sections 56.5.12, 56.5.13, 56.5.15).
#![allow(dead_code, reason = "each test file uses part of the model")]

use hs_sophron_stm32h7_fdcan::{
    CCCR, CCCR_ASM, CCCR_BRSE, CCCR_CCE, CCCR_CSR, CCCR_DAR, CCCR_EFBI, CCCR_FDOE, CCCR_INIT,
    CCCR_MON, CCCR_NISO, CCCR_PXHD, CCCR_TEST, CCCR_TXP, DBTP, ECR, FDCAN2, GFC, IE, ILE, ILS, IR,
    IR_BO, MESSAGE_RAM, MESSAGE_RAM_WORDS, NBTP, PSR, PSR_BO, RWD, RXBC, RXESC, RXF0A, RXF0C,
    RXF0S, RXF1C, Registers, SIDFC, TDCR, TEST, TEST_LBCK, TXBAR, TXBC, TXBTO, TXEFC, TXESC, TXFQS,
    XIDAM, XIDFC,
};

/// The bits of CCCR that take a write only while INIT and CCE are 1.
const GUARDED: u32 = CCCR_ASM
    | CCCR_DAR
    | CCCR_FDOE
    | CCCR_BRSE
    | CCCR_PXHD
    | CCCR_EFBI
    | CCCR_TXP
    | CCCR_NISO
    | CCCR_TEST
    | CCCR_MON;

/// The registers that take a write only while INIT and CCE are 1.
pub const PROTECTED: [u32; 15] = [
    NBTP, DBTP, TDCR, RWD, GFC, SIDFC, XIDFC, XIDAM, RXF0C, RXBC, RXF1C, RXESC, TXBC, TXESC, TXEFC,
];

/// A frame on the bus, as the model sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusFrame {
    pub id: u32,
    pub extended: bool,
    pub remote: bool,
    pub fd: bool,
    pub switched: bool,
    pub data: Vec<u8>,
}

impl BusFrame {
    pub fn standard(id: u32, data: &[u8]) -> BusFrame {
        BusFrame {
            id,
            extended: false,
            remote: false,
            fd: false,
            switched: false,
            data: data.to_vec(),
        }
    }

    pub fn extended(id: u32, data: &[u8]) -> BusFrame {
        BusFrame {
            extended: true,
            ..BusFrame::standard(id, data)
        }
    }
}

/// One controller.
#[derive(Clone, Debug)]
pub struct Controller {
    pub cccr: u32,
    pub test: u32,
    pub registers: std::collections::BTreeMap<u32, u32>,
    pub ecr: u32,
    pub psr: u32,
    pub ir: u32,
    pub rx_get: u32,
    pub rx_put: u32,
    pub rx_fill: u32,
    pub tx_put: u32,
    pub tx_pending: u32,
    pub txbto: u32,
    /// The value of INIT that the last write gave, and whether a read of CCCR gave it since.
    pub init_written: u32,
    pub init_seen: bool,
    /// Reads of CCCR that still give the old INIT after a write that changes it.
    pub init_lag_left: u32,
    pub init_shown: u32,
}

impl Controller {
    fn reset() -> Controller {
        let mut registers = std::collections::BTreeMap::new();
        registers.insert(NBTP, 0x0600_0A03);
        registers.insert(DBTP, 0x0000_0A33);
        registers.insert(XIDAM, 0x1FFF_FFFF);
        Controller {
            cccr: CCCR_INIT,
            test: 0,
            registers,
            ecr: 0,
            psr: 0x0000_0707,
            ir: 0,
            rx_get: 0,
            rx_put: 0,
            rx_fill: 0,
            tx_put: 0,
            tx_pending: 0,
            txbto: 0,
            init_written: CCCR_INIT,
            init_seen: true,
            init_lag_left: 0,
            init_shown: CCCR_INIT,
        }
    }

    fn register(&self, offset: u32) -> u32 {
        self.registers.get(&offset).copied().unwrap_or(0)
    }

    fn configurable(&self) -> bool {
        self.cccr & (CCCR_INIT | CCCR_CCE) == CCCR_INIT | CCCR_CCE
    }

    fn word_address(&self, offset: u32) -> u32 {
        (self.register(offset) & 0xFFFC) >> 2
    }

    fn rx_size(&self) -> u32 {
        (self.register(RXF0C) >> 16) & 0x7F
    }

    fn tx_size(&self) -> u32 {
        (self.register(TXBC) >> 24) & 0x3F
    }
}

/// The words of an element for a data field size code (RM0433, table 493).
pub fn element_words(code: u32) -> u32 {
    [4, 5, 6, 7, 8, 10, 14, 18][usize::try_from(code & 0b111).unwrap()]
}

/// The data length code of a length.
fn code_of(length: usize) -> u32 {
    let lengths = [0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 16, 20, 24, 32, 48, 64];
    u32::try_from(lengths.iter().position(|&l| l == length).unwrap()).unwrap()
}

fn length_of(code: u32, fd: bool) -> usize {
    let lengths = [0, 1, 2, 3, 4, 5, 6, 7, 8, 12, 16, 20, 24, 32, 48, 64];
    let length = lengths[usize::try_from(code & 0xF).unwrap()];
    if fd { length } else { length.min(8) }
}

/// The FDCAN block.
pub struct Model {
    pub controllers: [Controller; 2],
    pub ram: Vec<u32>,
    /// Each write, in order: the offset and the value.
    pub writes: Vec<(u32, u32)>,
    /// Each read of a register or of the message RAM.
    pub reads: u64,
    /// The frames that went out on the bus of each controller.
    pub bus: [Vec<BusFrame>; 2],
    /// A write of a protected register or of a guarded bit of CCCR while INIT and CCE were not 1.
    pub guarded_violations: u32,
    /// A write that changed INIT before a read of CCCR gave the value of the write before.
    pub init_violations: u32,
    /// The controllers ignore each write of CCCR, as with no kernel clock.
    pub frozen: bool,
    /// The controllers ignore each write to CCE.
    pub cce_stuck: bool,
    /// The controllers ignore each write to this offset of an instance.
    pub dropped: Option<u32>,
    /// The reads of CCCR after a write that changes INIT that still give the old value.
    pub init_lag: u32,
    /// No other node acknowledges, so a frame stays pending in the Tx FIFO.
    pub no_ack: bool,
    /// The loopback path loses each frame.
    pub loopback_lost: bool,
    /// The loopback path inverts the first data byte of each frame.
    pub loopback_flips: bool,
    /// RXF0S gives this get index in place of its own.
    pub forced_get: Option<u32>,
}

impl Default for Model {
    fn default() -> Model {
        Model::new()
    }
}

impl Model {
    pub fn new() -> Model {
        Model {
            controllers: [Controller::reset(), Controller::reset()],
            ram: vec![0; usize::try_from(MESSAGE_RAM_WORDS).unwrap()],
            writes: Vec::new(),
            reads: 0,
            bus: [Vec::new(), Vec::new()],
            guarded_violations: 0,
            init_violations: 0,
            frozen: false,
            cce_stuck: false,
            dropped: None,
            init_lag: 0,
            no_ack: false,
            loopback_lost: false,
            loopback_flips: false,
            forced_get: None,
        }
    }

    fn split(offset: u32) -> (usize, u32) {
        if offset >= FDCAN2 {
            (1, offset - FDCAN2)
        } else {
            (0, offset)
        }
    }

    /// Gives the writes to the registers of controller `index`, as offsets in the instance.
    pub fn register_writes(&self, index: usize) -> Vec<(u32, u32)> {
        let base = [0, FDCAN2][index];
        self.writes
            .iter()
            .filter(|(offset, _)| *offset >= base && *offset < base + 0x400)
            .map(|(offset, value)| (offset - base, *value))
            .collect()
    }

    /// Gives the words of the message RAM that were written.
    pub fn ram_writes(&self) -> Vec<u32> {
        self.writes
            .iter()
            .filter(|(offset, _)| *offset >= MESSAGE_RAM)
            .map(|(offset, _)| (offset - MESSAGE_RAM) / 4)
            .collect()
    }

    /// Puts controller `index` in the bus-off state, as the controller does when TEC passes 255.
    pub fn bus_off(&mut self, index: usize) {
        let controller = &mut self.controllers[index];
        controller.psr |= PSR_BO;
        controller.cccr |= CCCR_INIT;
        controller.init_shown |= CCCR_INIT;
        controller.ecr = (controller.ecr & !0xFF) | 0xFF;
        controller.ir |= IR_BO;
    }

    /// Gives a frame of another node to controller `index`.
    pub fn deliver(&mut self, index: usize, frame: &BusFrame) {
        if self.controllers[index].cccr & CCCR_INIT != 0 {
            return;
        }
        self.accept(index, frame);
    }

    fn write_cccr(&mut self, index: usize, value: u32) {
        if self.frozen {
            return;
        }
        let controller = &mut self.controllers[index];
        let old = controller.cccr;
        let configurable = controller.configurable();
        let new_init = value & CCCR_INIT;
        if new_init != controller.init_written {
            if !controller.init_seen {
                self.init_violations += 1;
            }
            controller.init_written = new_init;
            controller.init_seen = false;
            controller.init_lag_left = self.init_lag;
        }
        let mut cccr = (old & !CCCR_INIT) | new_init;
        let cce_allowed = old & CCCR_INIT != 0 && !self.cce_stuck;
        if cce_allowed {
            cccr = (cccr & !CCCR_CCE) | (value & CCCR_CCE);
        }
        if new_init == 0 {
            cccr &= !CCCR_CCE;
        }
        let asked = value & GUARDED;
        if configurable {
            cccr = (cccr & !GUARDED) | asked;
        } else {
            if asked & !old & GUARDED != 0 {
                self.guarded_violations += 1;
            }
            // TEST and MON can be cleared at any time.
            cccr &= !((CCCR_TEST | CCCR_MON) & !value);
        }
        cccr = (cccr & !CCCR_CSR) | (value & CCCR_CSR);
        if cccr & CCCR_TEST == 0 {
            controller.test = 0;
        }
        if cccr & CCCR_CCE != 0 && old & CCCR_CCE == 0 {
            controller.rx_get = 0;
            controller.rx_put = 0;
            controller.rx_fill = 0;
            controller.tx_put = 0;
            controller.tx_pending = 0;
            controller.txbto = 0;
        }
        controller.cccr = cccr;
        if controller.init_lag_left == 0 {
            controller.init_shown = cccr & CCCR_INIT;
        }
    }

    fn read_cccr(&mut self, index: usize) -> u32 {
        let controller = &mut self.controllers[index];
        if controller.init_lag_left > 0 {
            controller.init_lag_left -= 1;
            if controller.init_lag_left == 0 {
                controller.init_shown = controller.cccr & CCCR_INIT;
            }
        } else {
            controller.init_shown = controller.cccr & CCCR_INIT;
        }
        let value = (controller.cccr & !CCCR_INIT) | controller.init_shown;
        if controller.init_shown == controller.init_written {
            controller.init_seen = true;
        }
        value
    }

    fn write_register(&mut self, index: usize, offset: u32, value: u32) {
        if self.dropped == Some(offset) {
            return;
        }
        if offset == CCCR {
            self.write_cccr(index, value);
            return;
        }
        let controller = &mut self.controllers[index];
        if PROTECTED.contains(&offset) {
            if !controller.configurable() {
                self.guarded_violations += 1;
                return;
            }
            controller.registers.insert(offset, value);
            return;
        }
        if offset == TEST {
            if controller.cccr & CCCR_TEST != 0 {
                controller.test = value & 0x70;
            }
            return;
        }
        if offset == IR {
            controller.ir &= !value;
            return;
        }
        if offset == RXF0A {
            let size = controller.rx_size();
            if controller.rx_fill > 0 && size > 0 {
                let acknowledged = (value & 0x3F) + 1;
                let removed = (acknowledged + size - controller.rx_get) % size;
                let removed = if removed == 0 { size } else { removed };
                controller.rx_fill = controller.rx_fill.saturating_sub(removed);
                controller.rx_get = acknowledged % size;
            }
            return;
        }
        if offset == TXBAR {
            if controller.cccr & CCCR_CCE != 0 {
                return;
            }
            self.add_requests(index, value);
            return;
        }
        controller.registers.insert(offset, value);
    }

    fn add_requests(&mut self, index: usize, value: u32) {
        let size = self.controllers[index].tx_size();
        for buffer in 0..size {
            if value & (1 << buffer) == 0 {
                continue;
            }
            let controller = &mut self.controllers[index];
            if buffer != controller.tx_put || controller.tx_pending >= size {
                continue;
            }
            controller.tx_put = (controller.tx_put + 1) % size;
            controller.tx_pending += 1;
            controller.txbto &= !(1 << buffer);
            self.send(index, buffer);
        }
    }

    /// Reads the Tx buffer `buffer` and sends it, when the node is on the bus.
    fn send(&mut self, index: usize, buffer: u32) {
        let controller = &self.controllers[index];
        if controller.cccr & CCCR_INIT != 0 {
            return;
        }
        let looped = controller.test & TEST_LBCK != 0;
        let monitoring = controller.cccr & CCCR_MON != 0;
        if monitoring && !looped {
            return;
        }
        if self.no_ack && !looped {
            return;
        }
        let size = element_words(controller.register(TXESC));
        let element = controller.word_address(TXBC) + buffer * size;
        let frame = self.tx_frame(index, element, size);
        let controller = &mut self.controllers[index];
        controller.tx_pending -= 1;
        controller.txbto |= 1 << buffer;
        if !monitoring {
            self.bus[index].push(frame.clone());
        }
        if looped && !self.loopback_lost {
            let mut echo = frame;
            if self.loopback_flips {
                if let Some(first) = echo.data.first_mut() {
                    *first ^= 0xFF;
                }
            }
            self.accept(index, &echo);
        }
    }

    /// Reads a Tx buffer element, with the format rules of CCCR (RM0433, table 492).
    fn tx_frame(&self, index: usize, element: u32, size: u32) -> BusFrame {
        let controller = &self.controllers[index];
        let first = self.ram[usize::try_from(element).unwrap()];
        let second = self.ram[usize::try_from(element + 1).unwrap()];
        let extended = first & (1 << 30) != 0;
        let fd = controller.cccr & CCCR_FDOE != 0 && second & (1 << 21) != 0;
        let switched = fd && controller.cccr & CCCR_BRSE != 0 && second & (1 << 20) != 0;
        let length = length_of(second >> 16, fd).min(usize::try_from((size - 2) * 4).unwrap());
        let mut data = Vec::new();
        for byte in 0..length {
            let word = self.ram[usize::try_from(element + 2).unwrap() + byte / 4];
            data.push(word.to_le_bytes()[byte % 4]);
        }
        BusFrame {
            id: if extended {
                first & 0x1FFF_FFFF
            } else {
                (first >> 18) & 0x7FF
            },
            extended,
            remote: first & (1 << 29) != 0,
            fd,
            switched,
            data,
        }
    }

    /// The acceptance filtering of a received frame (RM0433, figures 739 and 740).
    fn accept(&mut self, index: usize, frame: &BusFrame) {
        let controller = &self.controllers[index];
        let gfc = controller.register(GFC);
        let (reject_remote, non_matching) = if frame.extended {
            (gfc & 1 != 0, (gfc >> 2) & 0b11)
        } else {
            (gfc & 0b10 != 0, (gfc >> 4) & 0b11)
        };
        if frame.remote && reject_remote {
            return;
        }
        let decision = if frame.extended {
            self.extended_match(index, frame.id)
        } else {
            self.standard_match(index, frame.id)
        };
        let store = match decision {
            Some(store) => store,
            None => non_matching == 0,
        };
        if store {
            self.store(index, frame);
        }
    }

    /// Gives `Some(true)` when the first matching standard filter stores into Rx FIFO 0, `Some(false)`
    /// when it rejects or stores elsewhere, and `None` when no filter matches.
    fn standard_match(&self, index: usize, id: u32) -> Option<bool> {
        let controller = &self.controllers[index];
        let sidfc = controller.register(SIDFC);
        let count = (sidfc >> 16) & 0xFF;
        let start = controller.word_address(SIDFC);
        for filter in 0..count {
            let word = self.ram[usize::try_from(start + filter).unwrap()];
            let kind = word >> 30;
            let action = (word >> 27) & 0b111;
            let first = (word >> 16) & 0x7FF;
            let second = word & 0x7FF;
            if action == 0 || kind == 0b11 {
                continue;
            }
            let matched = match kind {
                0b00 => first <= id && id <= second,
                0b01 => id == first || id == second,
                _ => id & second == first & second,
            };
            if matched {
                return Some(action == 0b001);
            }
        }
        None
    }

    fn extended_match(&self, index: usize, id: u32) -> Option<bool> {
        let controller = &self.controllers[index];
        let xidfc = controller.register(XIDFC);
        let count = (xidfc >> 16) & 0xFF;
        let start = controller.word_address(XIDFC);
        let id = id & controller.register(XIDAM);
        for filter in 0..count {
            let f0 = self.ram[usize::try_from(start + 2 * filter).unwrap()];
            let f1 = self.ram[usize::try_from(start + 2 * filter + 1).unwrap()];
            let action = f0 >> 29;
            let kind = f1 >> 30;
            let first = f0 & 0x1FFF_FFFF;
            let second = f1 & 0x1FFF_FFFF;
            if action == 0 {
                continue;
            }
            let matched = match kind {
                0b00 | 0b11 => first <= id && id <= second,
                0b01 => id == first || id == second,
                _ => id & second == first & second,
            };
            if matched {
                return Some(action == 0b001);
            }
        }
        None
    }

    /// Stores a frame in Rx FIFO 0, in 32-bit portions, as far as the element holds it.
    fn store(&mut self, index: usize, frame: &BusFrame) {
        let controller = &self.controllers[index];
        let size = controller.rx_size();
        if size == 0 || controller.rx_fill >= size {
            self.controllers[index].ir |= 1 << 3;
            return;
        }
        let words = element_words(controller.register(RXESC));
        let element = controller.word_address(RXF0C) + controller.rx_put * words;
        let mut first = if frame.extended {
            (1 << 30) | frame.id
        } else {
            frame.id << 18
        };
        if frame.remote {
            first |= 1 << 29;
        }
        let mut second = code_of(frame.data.len()) << 16;
        if frame.fd {
            second |= 1 << 21;
        }
        if frame.switched {
            second |= 1 << 20;
        }
        let base = usize::try_from(element).unwrap();
        self.ram[base] = first;
        self.ram[base + 1] = second;
        let capacity = usize::try_from((words - 2) * 4).unwrap();
        let stored = frame.data.len().min(capacity);
        for (word, chunk) in frame.data[..stored].chunks(4).enumerate() {
            let mut bytes = [0u8; 4];
            bytes[..chunk.len()].copy_from_slice(chunk);
            self.ram[base + 2 + word] = u32::from_le_bytes(bytes);
        }
        let controller = &mut self.controllers[index];
        controller.rx_put = (controller.rx_put + 1) % size;
        controller.rx_fill += 1;
        controller.ir |= 1;
    }
}

impl Registers for Model {
    fn read(&mut self, offset: u32) -> u32 {
        self.reads += 1;
        if offset >= MESSAGE_RAM {
            return self.ram[usize::try_from((offset - MESSAGE_RAM) / 4).unwrap()];
        }
        let (index, offset) = Model::split(offset);
        if offset == CCCR {
            return self.read_cccr(index);
        }
        let forced_get = self.forced_get;
        let controller = &mut self.controllers[index];
        match offset {
            TEST => controller.test | (1 << 7),
            ECR => {
                let value = controller.ecr;
                controller.ecr &= !(0xFF << 16);
                value
            }
            PSR => {
                let value = controller.psr;
                controller.psr |= 0x707;
                value
            }
            IR => controller.ir,
            RXF0S => {
                let get = forced_get.unwrap_or(controller.rx_get);
                controller.rx_fill | (get << 8) | (controller.rx_put << 16)
            }
            TXFQS => {
                let size = controller.tx_size();
                let full = u32::from(size > 0 && controller.tx_pending >= size);
                (size - controller.tx_pending.min(size)) | (controller.tx_put << 16) | (full << 21)
            }
            TXBTO => controller.txbto,
            IE | ILS | ILE => controller.register(offset),
            _ => controller.register(offset),
        }
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.writes.push((offset, value));
        if offset >= MESSAGE_RAM {
            self.ram[usize::try_from((offset - MESSAGE_RAM) / 4).unwrap()] = value;
            return;
        }
        let (index, offset) = Model::split(offset);
        self.write_register(index, offset, value);
    }
}
