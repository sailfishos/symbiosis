// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! I²C device control.

use super::devices::*;
use super::BUS_PATH;
use crate::attr::{write_attribute, Attribute, Write};
use crate::i2cdev::I2cDev;
use std::fs::{self, read_dir};
use std::io::{self, Error, ErrorKind};
use std::path::{Path, PathBuf};

/// Finds the number of the TOH I²C bus.
///
/// This can be also used for determining the right i2c-dev character device.
pub(crate) fn find_toh_i2c_bus() -> io::Result<u8> {
    // Note that this would not handle multiple results properly but we don't expect more than one
    // matching directory in this path.
    read_dir(BUS_PATH)?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_type()
                .map(|metadata| metadata.is_dir())
                .unwrap_or(false)
        })
        .map(|entry| entry.file_name())
        .filter_map(|name| name.to_str()?.strip_prefix("i2c-")?.parse::<u8>().ok())
        .next()
        .ok_or(Error::new(
            ErrorKind::NotFound,
            "i2c directory was not found in i2c bus directory, is the driver loaded?",
        ))
}

/// Control devices available via I²C bus.
#[derive(Debug)]
pub struct I2cBus {
    bus: u8,
    new_device: Attribute<Write>,
    delete_device: Attribute<Write>,
}

impl I2cBus {
    /// Create new instance for given I²C bus.
    pub(crate) fn for_bus(bus: u8) -> io::Result<Self> {
        let path = Path::new(BUS_PATH).join(format!("i2c-{bus}"));
        Ok(Self {
            bus,
            new_device: Attribute::writable(path.join("new_device"))?,
            delete_device: Attribute::writable(path.join("delete_device"))?,
        })
    }

    /// Create new instance for TOH I²C bus.
    pub fn toh_bus() -> io::Result<Self> {
        let bus = find_toh_i2c_bus()?;
        log::debug!("Found TOH bus i2c-{bus}");
        Self::for_bus(bus)
    }

    /// Create new [`I2cDev`] for this bus.
    pub fn i2c_dev(&self) -> io::Result<I2cDev> {
        I2cDev::for_bus(self.bus)
    }

    /// Adds I²C target device to the bus, optionally with a specified name.
    ///
    /// Use the returned [`I2cTarget`] to remove it afterwards.
    pub fn add_target(&mut self, address: u8, name: Option<&str>) -> io::Result<I2cTarget> {
        let name = name.unwrap_or("none");
        log::debug!(
            "Adding target 0x{address:02x} to i2c-{} for {name}",
            self.bus
        );

        // Check if the device already exists!
        let path = self
            .new_device
            .path
            .with_file_name(format!("{}-{:04x}", self.bus, address));
        if path.exists() {
            let current_name = fs::read_to_string(path.join("name"))?;
            let current_name = current_name.trim_end();
            if current_name != name {
                // Wrong name, remove and add again
                log::debug!("Found {address:04x} with name '{current_name}', removing first");
                self.delete_device
                    .write(format!("0x{address:02x}\n").as_bytes())?;
            } else {
                // Already there
                log::debug!("Already have 0x{address:02x}");
                return Ok(I2cTarget { path, address });
            }
        }

        self.new_device
            .write(format!("{name} 0x{address:02x}\n").as_bytes())?;
        log::debug!("Added target 0x{address:02x}");
        Ok(I2cTarget { path, address })
    }

    /// Removes all devices from the bus.
    ///
    /// Returns [`Err`] if removing any target device fails but tries to remove all of them.
    pub(crate) fn remove_all_targets(&mut self) -> io::Result<()> {
        log::debug!("Removing all targets from i2c-{}", self.bus);
        // Find all directories that start with "N-", where N is bus number, get the addresses from
        // those names and try to remove _all_ of them.
        let failures = Devices::<u8>::new(
            Path::new(BUS_PATH).join(format!("i2c-{}", self.bus)),
            self.bus,
        )?
        .filter_map(Result::ok)
        .map(|Device { address, .. }| {
            log::debug!("Removing target 0x{address:02x} from i2c-{}", self.bus);
            self.delete_device
                .write(format!("0x{address:02x}\n").as_bytes())
        })
        .filter_map(Result::err)
        .collect::<Vec<_>>();
        // Returning the first error if any.
        if let Some(error) = failures.into_iter().next() {
            Err(error)
        } else {
            Ok(())
        }
    }

    /// Iterator through all I²C devices on the bus.
    pub fn devices(&self) -> io::Result<impl Iterator<Item = io::Result<I2cTarget>> + '_> {
        Devices::<u8>::new(
            Path::new(BUS_PATH).join(format!("i2c-{}", self.bus)),
            self.bus,
        )
        .map(|iterator| iterator.map(|result| result.map(I2cTarget::from)))
    }
}

/// Target device that has an address on the bus.
#[derive(Debug)]
pub struct I2cTarget {
    path: PathBuf,
    pub address: u8,
}

impl From<Device<u8>> for I2cTarget {
    fn from(device: Device<u8>) -> Self {
        let Device { address, path } = device;
        Self { path, address }
    }
}

impl I2cTarget {
    /// Read device name.
    pub fn name(&self) -> io::Result<String> {
        Ok(fs::read_to_string(self.path.join("name"))?
            .trim_end()
            .to_owned())
    }

    /// Remove the target device from the bus.
    pub fn remove(self) -> io::Result<()> {
        let I2cTarget { path, address } = self;
        log::debug!("Removing target 0x{address:02x}");
        write_attribute(
            path.with_file_name("delete_device"),
            format!("0x{address:02x}\n").as_bytes(),
        )
    }
}
