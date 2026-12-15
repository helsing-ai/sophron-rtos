//! Boot-sector rejection. Sector zero of a removable card is whatever the last
//! thing to write it left there, and every field below is read before anything has
//! been established about the volume — so each is checked, and each check is what
//! separates "not an exFAT volume, offer to format it" from a card mounted and read
//! as nonsense (SPH-LIB-EXFAT-005, SPH-LIB-EXFAT-006).

use super::*;

/// A sector that passes every check, for a test to break one field of.
fn valid() -> [u8; 512] {
    let mut s = [0u8; 512];
    s[0..3].copy_from_slice(&[0xeb, 0x76, 0x90]);
    s[3..11].copy_from_slice(b"EXFAT   ");
    s[108] = 9; // 512 bytes per sector
    s[109] = 0; // one sector per cluster
    s[110] = 1; // one FAT
    s[510] = 0x55;
    s[511] = 0xaa;
    s
}

#[test]
fn the_reference_sector_is_accepted() {
    BootSector::check_is_valid(&valid()).expect("the fixture itself must pass");
}

/// Fewer bytes than a boot sector occupies. Everything below indexes offset 511
/// unconditionally, so the length is checked before any of it.
#[test]
fn a_short_sector_is_refused() {
    let full = valid();
    for len in [0usize, 1, 3, 11, 511] {
        let short = &full[..len];
        let err = BootSector::check_is_valid(short).unwrap_err();
        assert!(matches!(err, Error::TooShort), "len {len}: {err:?}");
    }
}

/// The jump boot, one byte at a time. An MBR or GPT in sector zero agrees with parts
/// of it, so a near-miss has to be refused as firmly as a wholly different sector.
#[test]
fn every_byte_of_the_jump_boot_is_required() {
    for at in 0..3 {
        let mut s = valid();
        s[at] ^= 0xff;
        let err = BootSector::check_is_valid(&s).unwrap_err();
        assert!(matches!(err, Error::InvalidJumpBoot), "byte {at}: {err:?}");
    }
}

/// The file system name, both when it is other text and when it is not text at all.
#[test]
fn a_sector_that_does_not_say_exfat_is_refused() {
    let mut other = valid();
    other[3..11].copy_from_slice(b"NTFS    ");
    let err = BootSector::check_is_valid(&other).unwrap_err();
    assert!(matches!(err, Error::InvalidFileSystemName), "{err:?}");

    let mut garbage = valid();
    garbage[3..11].copy_from_slice(&[0xff; 8]);
    let err = BootSector::check_is_valid(&garbage).unwrap_err();
    assert!(matches!(err, Error::InvalidFileSystemName), "{err:?}");
}

/// The boot signature, one byte at a time, for the same reason as the jump boot.
#[test]
fn every_byte_of_the_boot_signature_is_required() {
    for at in [510usize, 511] {
        let mut s = valid();
        s[at] ^= 0xff;
        let err = BootSector::check_is_valid(&s).unwrap_err();
        assert!(
            matches!(err, Error::InvalidBootSignature),
            "byte {at}: {err:?}"
        );
    }
}

/// A sector or cluster size the format does not allow. These two shifts are what
/// every size on the volume is derived from, so an out-of-range one overflows the
/// shift before it is ever a wrong number.
#[test]
fn an_impossible_geometry_is_refused() {
    for shift in [0u8, 8, 13, 255] {
        let mut s = valid();
        s[108] = shift;
        let err = BootSector::check_is_valid(&s).unwrap_err();
        assert!(
            matches!(err, Error::InvalidGeometry),
            "sector shift {shift}: {err:?}"
        );
    }

    // 32 MB is the largest cluster the format defines: the two shifts together may
    // not exceed 25.
    let mut too_big = valid();
    too_big[108] = 9;
    too_big[109] = 17;
    let err = BootSector::check_is_valid(&too_big).unwrap_err();
    assert!(matches!(err, Error::InvalidGeometry), "{err:?}");

    let mut largest = valid();
    largest[108] = 9;
    largest[109] = 16;
    BootSector::check_is_valid(&largest).expect("a 32 MB cluster is legal");
}

/// A volume has one FAT, or two if it is TexFAT. The count scales where the cluster
/// heap is expected to start, so a value outside that puts the heap somewhere the
/// volume does not have.
#[test]
fn a_fat_count_outside_the_format_is_refused() {
    for count in [0u8, 3, 255] {
        let mut s = valid();
        s[110] = count;
        let err = BootSector::check_is_valid(&s).unwrap_err();
        assert!(
            matches!(err, Error::InvalidGeometry),
            "fat count {count}: {err:?}"
        );
    }

    for count in [1u8, 2] {
        let mut s = valid();
        s[110] = count;
        BootSector::check_is_valid(&s).expect("one or two FATs is legal");
    }
}

/// A volume whose own sector size is not the one this reader was built for. Every
/// offset it computes is in units of the const generic, so such a volume would be
/// read at the wrong addresses rather than read wrongly.
#[test]
fn a_volume_of_another_sector_size_is_refused() {
    let mut s = valid();
    s[108] = 11; // 2048-byte sectors
    let aligned = aligned::Aligned::<aligned::A4, _>(s);
    let err = BootSector::try_from(&aligned).unwrap_err();
    assert!(matches!(err, Error::SectorSizeMismatch), "{err:?}");
}

/// The fields a mounted volume is driven by come back as written, little-endian.
#[test]
fn the_geometry_fields_decode() {
    let mut s = valid();
    s[80..84].copy_from_slice(&2048u32.to_le_bytes()); // fat_offset
    s[84..88].copy_from_slice(&256u32.to_le_bytes()); // fat_length
    s[88..92].copy_from_slice(&4096u32.to_le_bytes()); // cluster_heap_offset
    s[92..96].copy_from_slice(&1000u32.to_le_bytes()); // cluster_count
    s[96..100].copy_from_slice(&5u32.to_le_bytes()); // first_cluster_of_root_dir
    s[109] = 3; // eight sectors per cluster

    let aligned = aligned::Aligned::<aligned::A4, _>(s);
    let bs = BootSector::try_from(&aligned).expect("a well-formed sector must decode");

    assert_eq!(bs.fat_offset, 2048);
    assert_eq!(bs.fat_length, 256);
    assert_eq!(bs.cluster_heap_offset, 4096);
    assert_eq!(bs.cluster_count, 1000);
    assert_eq!(bs.first_cluster_of_root_dir, 5);
    assert_eq!(bs.bytes_per_sector, 512);
    assert_eq!(bs.sectors_per_cluster, 8);
    assert_eq!(bs.number_of_fats, 1);
}
