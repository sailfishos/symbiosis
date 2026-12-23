// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! Device interfaces.

use super::toh::PublishError;
use crate::{
    back_cover::Target,
    bus::{I2cTarget, I3cTarget},
};
use enumflags2::{bitflags, BitFlags};
use std::path::{Path, PathBuf};
use zbus::{
    fdo::{Error, Result},
    interface, ObjectServer,
};

struct I2cDevice {
    target: I2cTarget,
}

impl I2cDevice {
    fn new(target: I2cTarget) -> Self {
        Self { target }
    }
}

#[interface(name = "org.sailfishos.tohd1.I2cDevice")]
impl I2cDevice {
    #[zbus(property)]
    fn address(&self) -> u8 {
        self.target.address
    }

    #[zbus(property)]
    fn name(&self) -> Result<String> {
        self.target
            .name()
            .map_err(|error| Error::Failed(error.to_string()))
    }
}

struct I3cDevice {
    target: I3cTarget,
}

impl I3cDevice {
    fn new(target: I3cTarget) -> Self {
        Self { target }
    }
}

#[interface(name = "org.sailfishos.tohd1.I3cDevice")]
impl I3cDevice {
    #[zbus(property)]
    fn dynamic_address(&self) -> Result<u8> {
        self.target
            .dynamic_address()
            .map_err(|error| Error::Failed(error.to_string()))
    }

    #[zbus(property)]
    fn bcr(&self) -> Result<u8> {
        self.target
            .bcr()
            .map_err(|error| Error::Failed(error.to_string()))
    }

    #[zbus(property)]
    fn dcr(&self) -> Result<u8> {
        self.target
            .dcr()
            .map_err(|error| Error::Failed(error.to_string()))
    }

    #[zbus(property)]
    fn provisional_id(&self) -> Result<u64> {
        self.target
            .provisional_id()
            .map_err(|error| Error::Failed(error.to_string()))
    }
}

/// Published interfaces for device address.
#[bitflags]
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq)]
enum Interface {
    // TODO: Expose driver info in the same paths.
    I2cDevice,
    I3cDevice,
}

trait DevicePath {
    fn path(&self, base_path: &Path, address: u8) -> PathBuf;
}

impl DevicePath for BitFlags<Interface> {
    fn path(&self, base_path: &Path, address: u8) -> PathBuf {
        let address = format!("{:04x}", address);
        if self.contains(Interface::I2cDevice) {
            base_path.join("i2c").join(address)
        } else if self.contains(Interface::I3cDevice) {
            base_path.join("i3c").join(address)
        } else {
            panic!("The device does not have I2cDevice or I3cDevice");
        }
    }
}

/// Handle for published devices.
#[derive(Debug)]
pub(crate) struct DevicesHandle {
    devices: Vec<(BitFlags<Interface>, u8)>,
}

impl DevicesHandle {
    /// Publish devices.
    pub(crate) async fn publish(
        targets: Vec<Target>,
        object_server: &ObjectServer,
        base_path: &Path,
    ) -> std::result::Result<DevicesHandle, PublishError> {
        let mut devices = Vec::new();
        for target in targets.into_iter() {
            match target {
                Target::I2c(target) => {
                    let mut interfaces = BitFlags::default();
                    interfaces.insert(Interface::I2cDevice);
                    let address = target.address;
                    let path = interfaces.path(base_path, address);
                    let dev = I2cDevice::new(target);
                    object_server
                        .at(path.as_os_str().as_encoded_bytes(), dev)
                        .await?;
                    devices.push((interfaces, address));
                }
                Target::I3c(target) => {
                    let mut interfaces = BitFlags::default();
                    interfaces.insert(Interface::I3cDevice);
                    let address = target.dynamic_address()?;
                    let path = interfaces.path(base_path, address);
                    let dev = I3cDevice::new(target);
                    object_server
                        .at(path.as_os_str().as_encoded_bytes(), dev)
                        .await?;
                    devices.push((interfaces, address));
                }
            }
        }
        Ok(DevicesHandle { devices })
    }

    /// Unpublish all devices.
    ///
    /// Use the same `object_server` and `base_path` that was used in [`publish`](Self::publish).
    /// Tries to unpublish all and returns the first error if any.
    pub(crate) async fn unpublish(
        self,
        object_server: &ObjectServer,
        base_path: &Path,
    ) -> zbus::Result<()> {
        let mut results = Vec::new();
        for (interfaces, address) in self.devices.into_iter() {
            let path = interfaces.path(base_path, address);
            for interface in interfaces.iter() {
                match interface {
                    Interface::I2cDevice => results.push(
                        object_server
                            .remove::<I2cDevice, _>(path.as_os_str().as_encoded_bytes())
                            .await
                            .map(|_| ()),
                    ),
                    Interface::I3cDevice => results.push(
                        object_server
                            .remove::<I3cDevice, _>(path.as_os_str().as_encoded_bytes())
                            .await
                            .map(|_| ()),
                    ),
                }
            }
        }
        results.into_iter().collect()
    }
}
