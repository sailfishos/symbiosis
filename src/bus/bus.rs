// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! Toh_bus control.

use super::{i2c::*, i3c::*, BUS_PATH};
use crate::attr::*;
use enumflags2::{bitflags, BitFlags};
use std::fs;
use std::io::Result;

/// Finds the numbers of the TOH I²C and I3C buses.
pub(crate) fn find_toh_buses() -> Result<(u8, u8)> {
    use std::io::{Error, ErrorKind};
    // Note that this would not handle multiple results properly but we don't expect more than one
    // matching directory in this path.
    let dirs: Vec<_> = fs::read_dir(BUS_PATH)?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_type()
                .map(|metadata| metadata.is_dir())
                .unwrap_or(false)
        })
        .map(|entry| entry.file_name())
        .collect();
    let i2c = dirs
        .iter()
        .filter_map(|name| name.to_str()?.strip_prefix("i2c-")?.parse::<u8>().ok())
        .next()
        .ok_or(Error::new(
            ErrorKind::NotFound,
            format!("i2c directory was not found in {BUS_PATH}, is the driver loaded?"),
        ))?;
    let i3c = dirs
        .into_iter()
        .filter_map(|name| name.to_str()?.strip_prefix("i3c-")?.parse::<u8>().ok())
        .next()
        .ok_or(Error::new(
            ErrorKind::NotFound,
            format!("i3c directory was not found in {BUS_PATH}, is the driver loaded?"),
        ))?;
    Ok((i2c, i3c))
}

#[bitflags]
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) enum Reconfigure {
    Revoke = 1,
    ResetDaa = 2,
    Daa = 4,
}

trait AsBytes {
    fn as_bytes(&self) -> Vec<u8>;
}

impl AsBytes for BitFlags<Reconfigure> {
    fn as_bytes(&self) -> Vec<u8> {
        let value: u8 = char::from_digit(self.bits().into(), 10)
            .and_then(|value| value.try_into().ok())
            .expect("Value is within the range");
        vec![value, b'\n']
    }
}

/// Control over toh_bus device.
pub struct TohBus {
    i2c_bus: u8,
    i3c_bus: u8,
    reconfigure: Attribute<Write>,
}

impl TohBus {
    /// Create new instance for toh_bus.
    pub fn new() -> Result<Self> {
        let (i2c_bus, i3c_bus) = find_toh_buses()?;
        log::debug!("Found TOH bus i2c-{i2c_bus}, i3c-{i3c_bus}");
        Ok(Self {
            i2c_bus,
            i3c_bus,
            reconfigure: Attribute::writable(format!(
                "/sys/class/toh-bus/toh-{i2c_bus}/reconfigure"
            ))?,
        })
    }

    /// Check if I3C transactions are enabled on the toh_bus device.
    pub fn is_i3c_enabled(&self) -> Result<bool> {
        Ok(
            read_attribute_to_string(format!("/sys/class/toh-bus/toh-{}/i3c", self.i2c_bus))?
                == "1\n",
        )
    }

    /// Set whether I3C transactions are enabled on the toh_bus device.
    pub fn set_i3c_enabled(&self, enabled: bool) -> Result<()> {
        write_attribute(
            format!("/sys/class/toh-bus/toh-{}/i3c", self.i2c_bus),
            if enabled { b"1\n" } else { b"0\n" },
        )
    }

    /// Reconfigure the bus via device attribute.
    pub(crate) fn reconfigure(&self, reconfigure: BitFlags<Reconfigure>) -> Result<()> {
        self.reconfigure.write(&reconfigure.as_bytes())
    }

    /// Return [`I2cBus`] for this bus.
    pub fn i2c_bus(&mut self) -> Result<I2cBus> {
        I2cBus::for_bus(self.i2c_bus)
    }

    /// Return I3cBus for this bus.
    pub fn i3c_bus(&mut self) -> I3cBus<'_> {
        I3cBus::new(self, self.i3c_bus)
    }

    /// Revokes any open toh_bus file descriptors for the bus.
    pub fn revoke(&self) -> Result<()> {
        log::debug!("Revoking all open file descriptors on toh-{}", self.i2c_bus);
        self.reconfigure(Reconfigure::Revoke.into())
    }
}
