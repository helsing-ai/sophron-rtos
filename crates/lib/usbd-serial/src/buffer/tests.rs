#![allow(
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use core::convert::Infallible;

extern crate std;

const DATA: &[u8] = &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
const LEN: usize = 5;
type Buf = crate::buffer::Buffer<[u8; LEN]>;

#[test]
fn write() {
    let mut b = Buf::new([0; LEN]);

    assert_eq!(b.write(&DATA[0..2]), 2);
    assert_eq!(b.available_write(), LEN - 2);
    assert_eq!(b.available_read(), 2);

    assert_eq!(b.write(&DATA[0..5]), 3);
    assert_eq!(b.available_write(), 0);
    assert_eq!(b.available_read(), LEN);
}

#[test]
fn read() {
    let mut b = Buf::new([0; LEN]);

    assert_eq!(b.write(&DATA[0..4]), 4);

    b.read(3, |data| {
        assert_eq!(data, &DATA[0..3]);
        Ok::<usize, Infallible>(3)
    })
    .unwrap();
    b.read(1, |data| {
        assert_eq!(data, &DATA[3..4]);
        Ok::<usize, Infallible>(1)
    })
    .unwrap();
    b.read(1, |data| {
        assert_eq!(data, &[]);
        Ok::<usize, Infallible>(1)
    })
    .unwrap();
}

#[test]
fn clear() {
    let mut b = Buf::new([0; LEN]);

    b.write(&DATA[0..2]);
    b.clear();

    assert_eq!(b.available_write(), LEN);
    assert_eq!(b.available_read(), 0);
}

#[test]
fn discard() {
    let mut b = Buf::new([0; LEN]);

    assert_eq!(b.write(&DATA[0..4]), 4);
    b.read(2, |data| {
        assert_eq!(data, &DATA[0..2]);
        Ok::<usize, Infallible>(2)
    })
    .unwrap();

    assert_eq!(b.write(&DATA[4..7]), 3);
    b.read(5, |data| {
        assert_eq!(data, &DATA[2..7]);
        Ok::<usize, Infallible>(5)
    })
    .unwrap();

    assert_eq!(b.available_read(), 0);
}
