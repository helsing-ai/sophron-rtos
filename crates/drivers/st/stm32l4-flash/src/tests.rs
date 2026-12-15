// @relation(SPH-DRV-STM32L4-050, SPH-DRV-STM32L4-051, SPH-DRV-STM32L4-052, SPH-DRV-STM32L4-053, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the flash driver against a model of the flash interface and the flash memory.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;

/// The pages of a part with 256 KB of flash.
const PART_PAGES: u16 = 128;

/// A grant of two pages, 18 and 19, as a store of two copies uses.
const TWO_PAGES: Grant = Grant {
    first_page: 18,
    pages: 2,
};

/// A model of the flash interface and the flash memory of RM0394, section 3. Each operation takes
/// `busy_us` of model time. The model panics on each access that the manual forbids.
struct Model {
    memory: Vec<u32>,
    acr: u32,
    sr: u32,
    cr: u32,
    key_step: u8,
    /// The first word of a double word program, with its address.
    first_word: Option<(u32, u32)>,
    now_us: u64,
    busy_until_us: Option<u64>,
    busy_us: u64,
    /// When set, the error flags that the next operation sets.
    fail_with: Option<u32>,
    /// When true, the unlock sequence leaves FLASH_CR locked.
    lock_stuck: bool,
    erases: Vec<u16>,
    cache_resets: u32,
    writes: Vec<(u32, u32)>,
    /// When set, the next clock read after a read of BSY = 1 comes this many µs later, as when a
    /// task of a higher priority runs between the two reads.
    preempt_us: Option<u64>,
    /// When true, the bus does not take a write of a word of the flash memory.
    refuse_writes: bool,
    /// When set, the busy time of each operation after the next one.
    then_busy_us: Option<u64>,
    /// Each write of a register of the flash interface, in order.
    register_writes: Vec<(u32, u32)>,
    /// The last read of FLASH_SR showed BSY = 1.
    saw_busy: bool,
}

impl Model {
    fn new() -> Self {
        Self {
            memory: vec![0xFFFF_FFFF; (PAGE_BYTES * u32::from(MAX_PAGES) / 4) as usize],
            acr: 0x0000_0600,
            sr: 0,
            cr: 0xC000_0000,
            key_step: 0,
            first_word: None,
            now_us: 0,
            busy_until_us: None,
            busy_us: 20,
            fail_with: None,
            lock_stuck: false,
            erases: Vec::new(),
            cache_resets: 0,
            writes: Vec::new(),
            preempt_us: None,
            saw_busy: false,
            refuse_writes: false,
            then_busy_us: None,
            register_writes: Vec::new(),
        }
    }

    fn index(address: u32) -> usize {
        ((address - FLASH_BASE) / 4) as usize
    }

    fn busy(&self) -> bool {
        self.busy_until_us.is_some_and(|until| self.now_us < until)
    }

    fn start(&mut self) {
        self.busy_until_us = Some(self.now_us + self.busy_us);
        if let Some(us) = self.then_busy_us.take() {
            self.busy_us = us;
        }
        if let Some(flags) = self.fail_with.take() {
            self.sr |= flags;
        }
    }

    fn write_cr(&mut self, value: u32) {
        assert!(!self.busy(), "FLASH_CR written while BSY (section 3.3.5)");
        if value & CR_LOCK != 0 {
            self.cr |= CR_LOCK;
        }
        assert!(
            self.cr & CR_LOCK == 0 || value & (CR_PG | CR_PER | CR_STRT) == 0,
            "an operation bit written to a locked FLASH_CR"
        );
        let both = CR_PG | CR_PER;
        assert_ne!(
            value & both,
            both,
            "PG and PER together set PGSERR (section 3.3.7)"
        );
        if value & CR_STRT != 0 {
            assert!(value & CR_PER != 0, "STRT with no PER (section 3.7.6)");
            assert_eq!(self.sr & SR_ERRORS, 0, "an erase with error flags set");
            let page = ((value >> CR_PNB_SHIFT) & CR_PNB_MASK) as u16;
            let start = Self::index(FLASH_BASE + u32::from(page) * PAGE_BYTES);
            let words = (PAGE_BYTES / 4) as usize;
            self.memory[start..start + words].fill(0xFFFF_FFFF);
            self.erases.push(page);
            self.start();
        }
        self.cr = (self.cr & CR_LOCK) | (value & !CR_LOCK & !CR_STRT);
    }

    fn write_keyr(&mut self, value: u32) {
        let expected = if self.key_step == 0 { KEY1 } else { KEY2 };
        assert_eq!(
            value, expected,
            "a wrong key locks FLASH_CR until reset (section 3.3.5)"
        );
        self.key_step += 1;
        if self.key_step == 2 {
            self.key_step = 0;
            if !self.lock_stuck {
                self.cr &= !CR_LOCK;
            }
        }
    }

    fn write_acr(&mut self, value: u32) {
        if value & ACR_DCRST != 0 {
            assert_eq!(
                value & ACR_DCEN,
                0,
                "DCRST written with DCEN set (section 3.7.1)"
            );
            assert_eq!(self.acr & ACR_DCEN, 0, "DCRST written while DCEN was set");
            self.cache_resets += 1;
        }
        self.acr = value;
    }
}

impl Bus for Model {
    fn read_register(&mut self, offset: u32) -> u32 {
        self.now_us += 1;
        if offset == SR {
            let busy = if self.busy() { SR_BSY } else { 0 };
            self.saw_busy = busy != 0;
            return self.sr | busy;
        }
        if offset == CR {
            return self.cr;
        }
        if offset == ACR {
            return self.acr;
        }
        panic!("read of offset 0x{offset:02X}");
    }

    fn write_register(&mut self, offset: u32, value: u32) {
        self.register_writes.push((offset, value));
        if offset == SR {
            self.sr &= !value;
        } else if offset == CR {
            self.write_cr(value);
        } else if offset == KEYR {
            self.write_keyr(value);
        } else if offset == ACR {
            self.write_acr(value);
        } else {
            panic!("write of offset 0x{offset:02X}");
        }
    }

    fn write_word(&mut self, address: u32, value: u32) -> bool {
        if self.refuse_writes {
            return false;
        }
        assert!(
            self.cr & CR_PG != 0,
            "a flash write with no PG sets PGSERR (section 3.3.7)"
        );
        assert!(!self.busy(), "a flash write while BSY");
        self.writes.push((address, value));
        let Some((first_address, first_value)) = self.first_word.take() else {
            assert_eq!(address % 8, 0, "the first word is double-word aligned");
            self.first_word = Some((address, value));
            return true;
        };
        assert_eq!(
            address,
            first_address + 4,
            "the second word of the same double word"
        );
        let at = Self::index(first_address);
        if self.memory[at] != 0xFFFF_FFFF || self.memory[at + 1] != 0xFFFF_FFFF {
            self.sr |= SR_PROGERR;
            self.start();
            return true;
        }
        self.memory[at] = first_value;
        self.memory[at + 1] = value;
        self.start();
        true
    }

    fn read_word(&mut self, address: u32) -> u32 {
        self.memory[Self::index(address)]
    }

    fn now_us(&mut self) -> u64 {
        if self.saw_busy {
            if let Some(us) = self.preempt_us.take() {
                self.now_us += us;
            }
        }
        self.now_us
    }
}

fn two_page_flash() -> Flash<Model> {
    Flash::new(Model::new(), TWO_PAGES, PART_PAGES).expect("a valid grant")
}

/// A program writes the double word in two aligned words, in the byte order of the memory, and a
/// read gives it back.
///
/// @relation(SPH-DRV-STM32L4-050, scope=function, role=Verifies)
#[test]
fn program_then_read_back() {
    let mut flash = two_page_flash();
    let address = TWO_PAGES.base() + 16;
    let value = [1, 2, 3, 4, 5, 6, 7, 8];
    flash.program(address, value).expect("programmed");
    assert_eq!(flash.read(address), Ok(value));
    let model = flash.release();
    assert_eq!(
        model.writes,
        vec![(address, 0x0403_0201), (address + 4, 0x0807_0605)]
    );
}

/// An erase erases one page and sets each word of it to the erased value.
///
/// @relation(SPH-DRV-STM32L4-050, scope=function, role=Verifies)
#[test]
fn erase_one_page() {
    let mut flash = two_page_flash();
    let page_19 = TWO_PAGES.base() + PAGE_BYTES;
    flash.program(page_19, [0; 8]).expect("programmed");
    flash.program(TWO_PAGES.base(), [0; 8]).expect("programmed");
    flash.erase(19).expect("erased");
    assert_eq!(flash.read(page_19), Ok([0xFF; 8]));
    assert_eq!(
        flash.read(TWO_PAGES.base()),
        Ok([0; 8]),
        "page 18 keeps its data"
    );
    assert_eq!(flash.release().erases, vec![19]);
}

/// Each address outside the grant, and each unaligned address, is refused before any register
/// access; so is a page outside the grant.
///
/// @relation(SPH-DRV-STM32L4-050, scope=function, role=Verifies)
#[test]
fn outside_the_grant_is_refused() {
    let mut flash = two_page_flash();
    let base = TWO_PAGES.base();
    for address in [base - 8, base + 4, base + 2 * PAGE_BYTES, 0x0800_A000, 0] {
        assert_eq!(
            flash.program(address, [0; 8]),
            Err(Error::OutsideGrant),
            "0x{address:08X}"
        );
        assert_eq!(flash.read(address), Err(Error::OutsideGrant));
    }
    for page in [0, 17, 20, 127] {
        assert_eq!(flash.erase(page), Err(Error::OutsideGrant), "page {page}");
    }
    let model = flash.release();
    assert_eq!(model.now_us, 0, "no register access");
    assert!(model.writes.is_empty() && model.erases.is_empty());
}

/// A grant that is empty or that does not end inside the flash of the part is refused, and so is a
/// part with more pages than FLASH_CR.PNB can name.
///
/// @relation(SPH-DRV-STM32L4-050, scope=function, role=Verifies)
#[test]
fn a_grant_outside_the_part_is_refused() {
    for grant in [
        Grant {
            first_page: 18,
            pages: 0,
        },
        Grant {
            first_page: 127,
            pages: 2,
        },
        Grant {
            first_page: u16::MAX,
            pages: u16::MAX,
        },
    ] {
        assert!(
            Flash::new(Model::new(), grant, PART_PAGES).is_err(),
            "{grant:?}"
        );
    }
    let last_of_512k = Grant {
        first_page: 254,
        pages: 2,
    };
    assert!(Flash::new(Model::new(), last_of_512k, MAX_PAGES).is_ok());
    assert!(Flash::new(Model::new(), last_of_512k, PART_PAGES).is_err());
    let beyond_64k = Grant {
        first_page: 31,
        pages: 2,
    };
    assert!(Flash::new(Model::new(), beyond_64k, 32).is_err());
    assert!(Flash::new(Model::new(), TWO_PAGES, MAX_PAGES + 1).is_err());
}

/// Each operation unlocks FLASH_CR with the two keys and locks it again; between operations
/// FLASH_CR stays locked, with PG and PER clear.
///
/// @relation(SPH-DRV-STM32L4-051, scope=function, role=Verifies)
#[test]
fn locked_between_operations() {
    let mut flash = two_page_flash();
    flash.program(TWO_PAGES.base(), [0; 8]).expect("programmed");
    let cr = flash.release().cr;
    assert_ne!(cr & CR_LOCK, 0, "locked");
    assert_eq!(cr & (CR_PG | CR_PER), 0, "PG and PER clear");
    let mut flash = two_page_flash();
    flash.erase(18).expect("erased");
    let cr = flash.release().cr;
    assert_ne!(cr & CR_LOCK, 0);
    assert_eq!(cr & (CR_PG | CR_PER), 0);
}

/// Error flags of an earlier operation are cleared before the next one, so it does not fail with
/// PGSERR.
///
/// @relation(SPH-DRV-STM32L4-051, scope=function, role=Verifies)
#[test]
fn old_error_flags_are_cleared_first() {
    let mut model = Model::new();
    model.sr = SR_PGSERR | SR_PROGERR | SR_EOP;
    let mut flash = Flash::new(model, TWO_PAGES, PART_PAGES).expect("a valid grant");
    flash.erase(18).expect("erased");
}

/// An operation waits for an earlier one to end before it writes FLASH_CR.
///
/// @relation(SPH-DRV-STM32L4-051, scope=function, role=Verifies)
#[test]
fn waits_for_an_earlier_operation() {
    let mut model = Model::new();
    model.busy_until_us = Some(500);
    let mut flash = Flash::new(model, TWO_PAGES, PART_PAGES).expect("a valid grant");
    flash
        .program(TWO_PAGES.base(), [0; 8])
        .expect("programmed after the wait");
}

/// A FLASH_CR that stays locked after the keys is a failure, and no operation starts.
///
/// @relation(SPH-DRV-STM32L4-051, scope=function, role=Verifies)
#[test]
fn a_stuck_lock_is_a_failure() {
    let mut model = Model::new();
    model.lock_stuck = true;
    let mut flash = Flash::new(model, TWO_PAGES, PART_PAGES).expect("a valid grant");
    assert_eq!(flash.erase(18), Err(Error::Locked));
    assert!(flash.release().erases.is_empty());
}

/// An error flag after the operation is a failure that names the flags; a program over a word that
/// is not erased gives PROGERR.
///
/// @relation(SPH-DRV-STM32L4-052, scope=function, role=Verifies)
#[test]
fn error_flags_are_a_failure() {
    let mut flash = two_page_flash();
    let address = TWO_PAGES.base();
    flash.program(address, [0x11; 8]).expect("programmed");
    assert_eq!(
        flash.program(address, [0x22; 8]),
        Err(Error::Failed(SR_PROGERR))
    );
    for flag in [
        SR_WRPERR, SR_PGAERR, SR_SIZERR, SR_PGSERR, SR_MISERR, SR_FASTERR,
    ] {
        let mut model = Model::new();
        model.fail_with = Some(flag);
        let mut flash = Flash::new(model, TWO_PAGES, PART_PAGES).expect("a valid grant");
        assert_eq!(flash.erase(18), Err(Error::Failed(flag)), "flag 0x{flag:X}");
    }
}

/// An operation that stays busy past its longest time is a timeout, and the driver writes nothing
/// to the flash interface after it; the next operation waits for the end of the stuck one.
///
/// @relation(SPH-DRV-STM32L4-052, scope=function, role=Verifies)
#[test]
fn a_stuck_operation_is_a_timeout() {
    let mut model = Model::new();
    model.busy_us = ERASE_TIMEOUT_US + 10;
    let mut flash = Flash::new(model, TWO_PAGES, PART_PAGES).expect("a valid grant");
    assert_eq!(flash.erase(18), Err(Error::Timeout));
    let model = flash.release();
    let start = CR_PER | (18 << CR_PNB_SHIFT) | CR_STRT;
    assert_eq!(
        model.register_writes.last(),
        Some(&(CR, start)),
        "no write to the flash interface after the start of the erase"
    );
    assert_eq!(model.cache_resets, 0);

    let mut model = Model::new();
    model.busy_us = PROGRAM_TIMEOUT_US + 10;
    let mut flash = Flash::new(model, TWO_PAGES, PART_PAGES).expect("a valid grant");
    assert_eq!(flash.program(TWO_PAGES.base(), [0; 8]), Err(Error::Timeout));
    let model = flash.release();
    assert_eq!(
        model.register_writes.last(),
        Some(&(CR, CR_PG)),
        "no write to the flash interface after the words of the program"
    );

    let mut model = Model::new();
    model.busy_until_us = Some(ERASE_TIMEOUT_US / 2);
    let mut flash = Flash::new(model, TWO_PAGES, PART_PAGES).expect("a valid grant");
    flash
        .erase(19)
        .expect("waits for the earlier operation, then erases");
}

/// A preemption between the read of BSY and the read of the clock that lasts past the timeout,
/// while the operation ends, gives no timeout: the driver reads BSY again after the deadline, and
/// finishes the operation.
///
/// @relation(SPH-DRV-STM32L4-052, scope=function, role=Verifies)
#[test]
fn a_preemption_past_the_deadline_gives_no_false_timeout() {
    let mut model = Model::new();
    model.preempt_us = Some(PROGRAM_TIMEOUT_US * 10);
    let mut flash = Flash::new(model, TWO_PAGES, PART_PAGES).expect("a valid grant");
    let address = TWO_PAGES.base();
    flash
        .program(address, [0x5A; 8])
        .expect("the program ended during the preemption");
    assert_eq!(flash.read(address), Ok([0x5A; 8]));
    let model = flash.release();
    assert_ne!(model.cr & CR_LOCK, 0, "FLASH_CR locked after the operation");
    assert_eq!(model.cr & CR_PG, 0, "PG clear after the operation");
}

/// A bus that does not take the write of a word fails the program, and the driver locks FLASH_CR
/// again.
///
/// @relation(SPH-DRV-STM32L4-050, scope=function, role=Verifies)
#[test]
fn a_refused_word_write_fails_the_program() {
    let mut model = Model::new();
    model.refuse_writes = true;
    let mut flash = Flash::new(model, TWO_PAGES, PART_PAGES).expect("a valid grant");
    assert_eq!(
        flash.program(TWO_PAGES.base(), [0; 8]),
        Err(Error::NotWritten)
    );
    let model = flash.release();
    assert_ne!(model.cr & CR_LOCK, 0, "FLASH_CR locked");
    assert_eq!(model.cr & CR_PG, 0, "PG clear");
}

/// The timeouts are two times the longest times of DS11453, table 53.
///
/// @relation(SPH-DRV-STM32L4-052, scope=function, role=Verifies)
#[test]
fn timeouts_follow_table_53() {
    assert_eq!(ERASE_TIMEOUT_US, 2 * 24_470);
    // Two times 90.76 µs, in hundredths of a µs.
    let longest_program_hundredths_us = 9_076;
    assert!(PROGRAM_TIMEOUT_US * 100 >= 2 * longest_program_hundredths_us);
}

/// An erase resets the data cache with DCEN off, and leaves DCEN as it was; a program does not
/// reset it.
///
/// @relation(SPH-DRV-STM32L4-053, scope=function, role=Verifies)
#[test]
fn erase_resets_the_data_cache() {
    let mut flash = two_page_flash();
    flash.program(TWO_PAGES.base(), [0; 8]).expect("programmed");
    flash.erase(18).expect("erased");
    let model = flash.release();
    assert_eq!(model.cache_resets, 1);
    assert_eq!(model.acr, 0x0000_0600, "DCEN and ICEN as before");
}

/// An erase that times out and ends later is followed by a reset of the data cache before the next
/// read and before the next operation.
///
/// @relation(SPH-DRV-STM32L4-053, scope=function, role=Verifies)
#[test]
fn a_late_erase_resets_the_data_cache_before_the_next_access() {
    let mut model = Model::new();
    model.busy_us = ERASE_TIMEOUT_US + 10;
    let mut flash = Flash::new(model, TWO_PAGES, PART_PAGES).expect("a valid grant");
    assert_eq!(flash.erase(18), Err(Error::Timeout));
    // Each read checks BSY, and each check takes 1 µs of model time, so the erase ends during
    // these reads. The reads after its end give the erased value.
    for _ in 0..20 {
        flash.read(TWO_PAGES.base()).expect("a read in the grant");
    }
    assert_eq!(flash.read(TWO_PAGES.base()), Ok([0xFF; 8]));
    let model = flash.release();
    assert_eq!(
        model.cache_resets, 1,
        "one reset after the late erase ended"
    );
    assert!(!model.busy(), "the erase ended");

    let mut model = Model::new();
    model.busy_us = ERASE_TIMEOUT_US + 10;
    model.then_busy_us = Some(20);
    let mut flash = Flash::new(model, TWO_PAGES, PART_PAGES).expect("a valid grant");
    assert_eq!(flash.erase(18), Err(Error::Timeout));
    flash
        .program(TWO_PAGES.base(), [0; 8])
        .expect("programmed after the late erase");
    assert_eq!(flash.release().cache_resets, 1, "reset before the program");
}

/// The register offsets and bits are those of RM0394, section 3.7.
///
/// @relation(SPH-DRV-STM32L4-051, SPH-DRV-STM32L4-052, scope=function, role=Verifies)
#[test]
fn registers_of_section_3_7() {
    assert_eq!((ACR, KEYR, SR, CR), (0x00, 0x08, 0x10, 0x14));
    assert_eq!((KEY1, KEY2), (0x4567_0123, 0xCDEF_89AB));
    assert_eq!(SR_BSY, 0x0001_0000);
    assert_eq!(SR_ERRORS, 0x0000_03F8);
    assert_eq!(
        (CR_PG, CR_PER, CR_STRT, CR_LOCK),
        (1, 2, 0x1_0000, 0x8000_0000)
    );
    assert_eq!((ACR_DCEN, ACR_DCRST), (0x400, 0x1000));
}
