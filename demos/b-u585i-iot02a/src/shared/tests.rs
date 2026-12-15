// @relation(DEMO-U5-IOT-007, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use embedded_hal::i2c::{Error as _, NoAcknowledgeSource};

/// A bus that counts its transactions and refuses each address above 0x40.
#[derive(Default)]
struct Counting {
    transactions: u32,
}

impl ErrorType for Counting {
    type Error = ErrorKind;
}

impl I2c for Counting {
    fn transaction(&mut self, address: u8, _: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
        self.transactions += 1;
        if address > 0x40 {
            return Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address));
        }
        Ok(())
    }
}

/// Two handles reach one bus, and a bus error keeps its kind.
/// @relation(DEMO-U5-IOT-007, scope=function, role=Verifies)
#[test]
fn two_handles_reach_one_bus_and_keep_the_error_kind() {
    let bus = RefCell::new(Counting::default());
    let mut first = SharedI2c::new(&bus);
    let mut second = SharedI2c::new(&bus);
    assert_eq!(first.write(0x1E, &[0x60]), Ok(()));
    let refused = second.write(0x6B, &[0x0F]).expect_err("an address NACK");
    assert_eq!(
        refused.kind(),
        ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address)
    );
    assert_eq!(bus.borrow().transactions, 2);
}

/// A handle that finds the bus held gives an error, and no transaction reaches the bus.
/// @relation(DEMO-U5-IOT-007, scope=function, role=Verifies)
#[test]
fn a_held_bus_gives_an_error_and_no_transaction() {
    let bus = RefCell::new(Counting::default());
    let held = bus.borrow_mut();
    let mut handle = SharedI2c::new(&bus);
    assert_eq!(handle.write(0x1E, &[0x60]), Err(SharedError::Contended));
    drop(held);
    assert_eq!(bus.borrow().transactions, 0);
}
