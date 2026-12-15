// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! I²C / I3C character device access.

use crate::bus::find_toh_i2c_bus;
use libc::{self, ioctl};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{Error, Read, Result, Write};
use std::os::{
    fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd},
    unix::fs::{FileTypeExt, MetadataExt},
};
use std::path::Path;

// From Linux uapi
const I2C_SLAVE: libc::c_ulong = 0x0703;

// From Linux admin guide
const I2C_DEV_MAJOR: libc::c_uint = 89;

/// Checks that the device is char device with either major number 89 or one that belongs to
/// toh_bus subsystem.
///
/// Major number 89 is what Linux uses for i2c-dev devices. toh_bus reserves major number
/// dynamically.
fn is_compatible_device(file: &File) -> Result<bool> {
    let metadata = file.metadata()?;
    let rdev = metadata.rdev();
    if metadata.file_type().is_char_device() {
        if libc::major(rdev) == I2C_DEV_MAJOR {
            return Ok(true);
        }

        // Test for toh_bus device.
        let link = fs::read_link(format!(
            "/sys/dev/char/{}:{}/subsystem",
            libc::major(rdev),
            libc::minor(rdev)
        ))?;
        return Ok(link.file_name() == Some(OsStr::new("toh-bus")));
    }
    Ok(false)
}

/// Use i2c-dev compatible driver to talk with I²C bus.
#[derive(Debug)]
pub struct I2cDev {
    file: File,
}

impl I2cDev {
    /// Create new instance for path.
    ///
    /// The path must be a toh_bus or i2c-dev device file like `"/dev/toh-13"`.
    ///
    /// Note that TOH bus path may change, thus it is much better to use [`toh_dev`](Self::toh_dev)
    /// instead of this when trying to access TOH I²C / I3C bus.
    pub fn new<P: AsRef<Path>>(path: P) -> Result<Self> {
        let file = File::options().read(true).write(true).open(path)?;
        if is_compatible_device(&file)? {
            Ok(Self { file })
        } else {
            Err(Error::other(
                "Path does not belong to i2c-dev compatible device",
            ))
        }
    }

    /// Create instance for specified bus.
    pub(crate) fn for_bus(bus: u8) -> Result<Self> {
        let path = format!("/dev/toh-{bus}");
        log::debug!("Created TOH toh_bus device for '{path}'");
        I2cDev::new(path)
    }

    /// Create new instance for TOH I²C / I3C bus.
    pub fn toh_dev() -> Result<Self> {
        let bus = find_toh_i2c_bus()?;
        Self::for_bus(bus)
    }

    /// Create new instance from file descriptor.
    pub(crate) fn from_fd(fd: OwnedFd) -> Result<Self> {
        let file: File = fd.into();
        if is_compatible_device(&file)? {
            Ok(Self { file })
        } else {
            Err(Error::other(
                "Fd does not belong to i2c-dev compatible device",
            ))
        }
    }

    /// Set I²C / I3C device address.
    pub fn set_target_address(&mut self, address: u32) -> Result<()> {
        let raw_fd = self.file.as_raw_fd();

        // SAFETY: This is the right ioctl number and arguments are suitable.
        let result = unsafe { ioctl(raw_fd, I2C_SLAVE, address) };
        if result < 0 {
            Err(Error::last_os_error())?
        }
        Ok(())
    }
}

impl Read for I2cDev {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        self.file.read(buf)
    }
}

impl Write for I2cDev {
    fn write(&mut self, buf: &[u8]) -> Result<usize> {
        self.file.write(buf)
    }

    fn flush(&mut self) -> Result<()> {
        self.file.flush()
    }
}

impl AsFd for I2cDev {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.file.as_fd()
    }
}
