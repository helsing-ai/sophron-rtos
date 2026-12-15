use core::borrow::{Borrow, BorrowMut};
use core::cmp;

/// A mediocre buffer that allows for block access without extra copies but memmoves more than
/// necessary.
///
/// wpos points to the first byte that can be written rpos points at the next byte that can be read
///
/// invariants: 0 <= rpos <= wpos <= data.len()
pub struct Buffer<S: BorrowMut<[u8]>> {
    store: S,
    rpos: usize,
    wpos: usize,
}

impl<S: BorrowMut<[u8]>> Buffer<S> {
    pub fn new(store: S) -> Self {
        Self {
            store,
            rpos: 0,
            wpos: 0,
        }
    }

    // Clears the buffer
    pub fn clear(&mut self) {
        self.rpos = 0;
        self.wpos = 0;
    }

    // Amount of bytes available for reading
    pub fn available_read(&self) -> usize {
        self.wpos.saturating_sub(self.rpos)
    }

    // Amount of space in bytes available for writing
    pub fn available_write(&self) -> usize {
        self.available_write_without_discard()
            .saturating_add(self.rpos)
    }

    fn available_write_without_discard(&self) -> usize {
        self.store.borrow().len().saturating_sub(self.wpos)
    }

    // Writes as much as possible of data to the buffer and returns the number of bytes written
    pub fn write(&mut self, data: &[u8]) -> usize {
        if data.len() > self.available_write_without_discard() && self.rpos > 0 {
            // data doesn't fit in already available space, and there is data to discard
            self.discard_already_read_data();
        }

        let count = cmp::min(self.available_write_without_discard(), data.len());
        if count == 0 {
            // Buffer is full (or data is empty)
            return 0;
        }

        let end = self.wpos.saturating_add(count);
        let (Some(target), Some(source)) = (
            self.store.borrow_mut().get_mut(self.wpos..end),
            data.get(..count),
        ) else {
            return 0;
        };
        crate::copy_bytes(target, source);

        self.wpos = end;
        count
    }

    // Reserves max_count bytes of space for writing, and passes a slice pointing to them to a
    // closure for writing. The closure should return the number of bytes actually written and is
    // allowed to write less than max_bytes. If the callback returns an error, any written data is
    // ignored.
    pub fn write_all<E>(
        &mut self,
        max_count: usize,
        f: impl FnOnce(&mut [u8]) -> Result<usize, E>,
    ) -> Result<usize, E> {
        if max_count > self.available_write_without_discard() {
            // Data doesn't fit in currently available space
            if max_count > self.available_write() {
                // Data doesn't fit even if we discard already read data
                return Ok(0);
            }

            self.discard_already_read_data();
        }

        let wpos = self.wpos;
        let end = wpos.saturating_add(max_count);
        let Some(space) = self.store.borrow_mut().get_mut(wpos..end) else {
            return Ok(0);
        };
        f(space).map(|count| {
            self.wpos = wpos.saturating_add(count);
            count
        })
    }

    // Takes up to max_count bytes from the buffer and passes a slice pointing to them to a closure
    // for reading. The closure should return the number of bytes actually read and is allowed to
    // read less than max_bytes. If the callback returns an error, the data is not discarded from
    // the buffer.
    pub fn read<E>(
        &mut self,
        max_count: usize,
        f: impl FnOnce(&[u8]) -> Result<usize, E>,
    ) -> Result<usize, E> {
        let count = cmp::min(max_count, self.available_read());
        let rpos = self.rpos;
        let data = self
            .store
            .borrow()
            .get(rpos..rpos.saturating_add(count))
            .unwrap_or(&[]);

        f(data).map(|count| {
            self.rpos = rpos.saturating_add(count);
            count
        })
    }

    fn discard_already_read_data(&mut self) {
        let available = self.available_read();
        let rpos = self.rpos;
        let data = self.store.borrow_mut();
        // An index copy that moves each byte down; `get` holds no panic (SPH-DRV-USB-002).
        for index in 0..available {
            let value = data.get(rpos.saturating_add(index)).copied();
            if let (Some(value), Some(slot)) = (value, data.get_mut(index)) {
                *slot = value;
            }
        }

        self.wpos = self.wpos.saturating_sub(rpos);
        self.rpos = 0;
    }
}

/// Default backing store for the mediocre buffer
pub struct DefaultBufferStore([u8; 128]);

impl Default for DefaultBufferStore {
    fn default() -> Self {
        Self([0u8; 128])
    }
}

impl Borrow<[u8]> for DefaultBufferStore {
    fn borrow(&self) -> &[u8] {
        &self.0
    }
}

impl BorrowMut<[u8]> for DefaultBufferStore {
    fn borrow_mut(&mut self) -> &mut [u8] {
        &mut self.0
    }
}

#[cfg(test)]
mod tests;
