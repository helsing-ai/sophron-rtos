// @relation(SPH-PORT-100, SPH-SHIM-025, SPH-PORT-061, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The secret regions of the image table, and the order of the safe state: the outputs inactive
//! first, then each byte of each secret region zero (SPH-PORT-100). The chip layer gives the steps;
//! the order is here, so that a host test records it.

use hs_sophron_table::{
    REGION_DEVICE, REGION_EXECUTE, REGION_SECRET, REGION_SHARED, REGION_WRITE, RegionEntry, Table,
};
use hs_sophron_task::MAX_TASKS;

/// The largest number of secret regions: the build tool marks only the data region of a task
/// (SPH-PORT-100), and a system holds at most [`MAX_TASKS`] tasks.
pub const MAX_SECRET_REGIONS: usize = MAX_TASKS;

/// Tells whether a region record has the secret attribute.
pub fn is_secret(region: &RegionEntry) -> bool {
    region.attributes & REGION_SECRET != 0
}

/// Tells whether the safe state can set a secret region to zero: it is writable memory of one task,
/// not a device, not shared with a bus master or another task, not executable, and it does not pass
/// the end of the address space. A secret attribute on any other region is a defect of the table.
pub fn secret_region_valid(region: &RegionEntry) -> bool {
    let writable = region.attributes & REGION_WRITE != 0;
    let other = REGION_DEVICE | REGION_SHARED | REGION_EXECUTE;
    let plain = region.attributes & other == 0;
    let fits = region.base.checked_add(region.size).is_some();
    writable && plain && fits
}

/// The secret regions of an image table, at most [`MAX_SECRET_REGIONS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecretRegions {
    regions: [RegionEntry; MAX_SECRET_REGIONS],
    count: usize,
}

impl SecretRegions {
    /// No secret region.
    pub const NONE: SecretRegions = SecretRegions {
        regions: [NO_REGION; MAX_SECRET_REGIONS],
        count: 0,
    };

    /// Gives the secret regions.
    pub fn as_slice(&self) -> &[RegionEntry] {
        self.regions.get(..self.count).unwrap_or(&[])
    }
}

const NO_REGION: RegionEntry = RegionEntry {
    base: 0,
    size: 0,
    attributes: 0,
};

/// Writes the secret regions of a table into `found`, and tells whether each is valid
/// ([`secret_region_valid`]) and the table holds at most [`MAX_SECRET_REGIONS`] of them. When it
/// gives false, `found` holds no region, and the shim core refuses to boot. It writes in place, so
/// that the boot holds no copy of the regions on its stack.
pub fn find_secret_regions(table: &Table<'_>, found: &mut SecretRegions) -> bool {
    found.count = 0;
    for index in 0..table.header().region_count {
        let Some(region) = table.region(index) else {
            found.count = 0;
            return false;
        };
        if !is_secret(&region) {
            continue;
        }
        let valid = secret_region_valid(&region);
        let (true, Some(slot)) = (valid, found.regions.get_mut(found.count)) else {
            found.count = 0;
            return false;
        };
        *slot = region;
        found.count = found.count.saturating_add(1);
    }
    true
}

/// Gives the secret regions of a table, or `None` when [`find_secret_regions`] refuses the table.
pub fn secret_regions(table: &Table<'_>) -> Option<SecretRegions> {
    let mut found = SecretRegions::NONE;
    if !find_secret_regions(table, &mut found) {
        return None;
    }
    Some(found)
}

/// Gives the secret regions of image table bytes for the safe state of a fault outside the shim
/// core, for example a panic: none when the bytes are not a valid table or its secret regions are
/// not valid, because the shim core then never booted a task.
pub fn secret_regions_of(table: &[u8]) -> SecretRegions {
    let Ok(parsed) = Table::parse(table) else {
        return SecretRegions::NONE;
    };
    let Some(found) = secret_regions(&parsed) else {
        return SecretRegions::NONE;
    };
    found
}

/// The steps of the safe state that a chip layer gives (SPH-PORT-061, SPH-PORT-100).
pub trait SafeStateSteps {
    /// Puts each controlled pin in its inactive state, and stops each peripheral that the board
    /// names for the safe state.
    fn outputs_inactive(&mut self);

    /// Writes zero to the byte at `address`, which is in a valid secret region.
    fn zero_byte(&mut self, address: u32);
}

/// Applies the safe state in its order: the outputs inactive, then each byte of each secret region
/// zero, so that the clear does not delay the outputs (SPH-PORT-100). The caller then stops the
/// processor. A region that is not valid is not written.
pub fn apply_safe_state<S: SafeStateSteps>(steps: &mut S, secrets: &[RegionEntry]) {
    steps.outputs_inactive();
    for region in secrets {
        if !secret_region_valid(region) {
            continue;
        }
        for offset in 0..region.size {
            steps.zero_byte(region.base.saturating_add(offset));
        }
    }
}

#[cfg(test)]
mod tests;
