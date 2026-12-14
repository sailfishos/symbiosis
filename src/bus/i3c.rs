// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! I3C device control.

use super::bus::*;
use super::devices::*;
use super::BUS_PATH;
use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};

pub struct I3cBus<'bus> {
    bus: &'bus mut TohBus,
    dev: u8,
}

impl<'bus> I3cBus<'bus> {
    /// Create new instance for given I3C bus.
    pub(crate) fn new(bus: &'bus mut TohBus, dev: u8) -> Self {
        Self { bus, dev }
    }

    /// Call RSTDAA on the bus unbinding all drivers and resetting all addresses.
    pub fn reset(&mut self) -> Result<()> {
        log::debug!("Running RSTDAA");
        self.bus.reconfigure(Reconfigure::ResetDaa.into())
    }

    /// Run dynamic address assignment process on the bus.
    ///
    /// This gives I3C devices short addresses that the kernel can actually use. The kernel will
    /// also bind drivers to these addresses if those are available.
    pub fn daa(&mut self) -> Result<()> {
        log::debug!("Running DAA");
        self.bus
            .reconfigure(Reconfigure::ResetDaa | Reconfigure::Daa)
    }

    /// Iterator through all I²C devices on the bus.
    pub fn devices(&self) -> Result<impl Iterator<Item = Result<I3cTarget>> + '_> {
        Devices::<u64>::new(
            Path::new(BUS_PATH).join(format!("i3c-{}", self.dev)),
            self.dev,
        )
        .map(|iterator| iterator.map(|result| result.map(I3cTarget::from)))
    }
}

/// Target device that has an address on the bus.
#[derive(Debug)]
pub struct I3cTarget {
    path: PathBuf,
    pid: u64,
}

impl From<Device<u64>> for I3cTarget {
    fn from(device: Device<u64>) -> Self {
        let Device { address, path } = device;
        Self { path, pid: address }
    }
}

impl I3cTarget {
    /// Read Bus Characterization Register (BCR) value.
    pub fn bcr(&self) -> Result<u8> {
        fs::read_to_string(self.path.join("bcr")).and_then(|value| {
            u8::from_str_radix(value.trim_end(), 16)
                .map_err(|_| Error::new(ErrorKind::InvalidData, "Invalid value"))
        })
    }

    /// Read Device Characterization Register (DCR) value.
    pub fn dcr(&self) -> Result<u8> {
        fs::read_to_string(self.path.join("dcr")).and_then(|value| {
            u8::from_str_radix(value.trim_end(), 16)
                .map_err(|_| Error::new(ErrorKind::InvalidData, "Invalid value"))
        })
    }

    /// Read assigned dynamic address.
    pub fn dynamic_address(&self) -> Result<u8> {
        fs::read_to_string(self.path.join("dynamic_address")).and_then(|value| {
            u8::from_str_radix(value.trim_end(), 16)
                .map_err(|_| Error::new(ErrorKind::InvalidData, "Invalid address"))
        })
    }

    /// Get provisional ID.
    pub fn provisional_id(&self) -> Result<u64> {
        Ok(self.pid)
    }
}
