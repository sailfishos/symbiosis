// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! D-Bus proxy for the interface.

use super::error::*;
use std::collections::HashMap;
use zbus::{fdo, proxy};
use zvariant::{Optional, OwnedFd, OwnedValue};

/// Proxy trait for `org.sailfishos.tohd1.Toh` interface.
///
/// This the client side counterpart for [`crate::dbus::server::Toh`].
#[proxy(
    interface = "org.sailfishos.tohd1.Toh",
    default_service = "org.sailfishos.tohd1",
    default_path = "/org/sailfishos/tohd1/toh"
)]
pub trait Toh {
    #[zbus(property)]
    fn vendor_id(&self) -> fdo::Result<u16>;

    #[zbus(property)]
    fn product_id(&self) -> fdo::Result<u16>;

    #[zbus(property)]
    fn schema_version(&self) -> fdo::Result<Optional<u8>>;

    #[zbus(property)]
    fn serial_number(&self) -> fdo::Result<Optional<String>>;

    #[zbus(property)]
    fn vendor_name(&self) -> fdo::Result<Optional<String>>;

    #[zbus(property)]
    fn product_name(&self) -> fdo::Result<Optional<String>>;

    #[zbus(property)]
    fn vendor_website(&self) -> fdo::Result<Optional<String>>;

    #[zbus(property)]
    fn product_website(&self) -> fdo::Result<Optional<String>>;

    #[zbus(property)]
    fn leave_power_on(&self) -> fdo::Result<Optional<bool>>;

    #[zbus(property)]
    fn power_input_toh(&self) -> fdo::Result<Optional<bool>>;

    #[zbus(property)]
    fn firmware_version(&self) -> fdo::Result<Optional<String>>;

    #[zbus(property)]
    fn revision(&self) -> fdo::Result<Optional<u16>>;

    #[zbus(property)]
    fn extra_data(&self) -> fdo::Result<HashMap<String, OwnedValue>>;

    /// Borrow i2c-dev access to the I²C bus.
    ///
    /// Also powers up the TOH if it was powered down.
    ///
    /// Currently only available for processes running as root or as privileged group.
    async fn borrow_i2c_dev_access(&mut self) -> Result<OwnedFd, BorrowError>;

    /// Borrow i2c-dev access to the I²C bus.
    ///
    /// Set leave_power_on to true if you want the power to stay on after returning the access.
    ///
    /// See also [`borrow_i2c_dev_access`](Self::borrow_i2c_dev_access).
    async fn borrow_i2c_dev_access_with_power(
        &mut self,
        leave_power_on: bool,
    ) -> Result<OwnedFd, BorrowError>;

    /// Return i2c-dev access to the I²C bus.
    ///
    /// Also powers down the TOH unless power was requested to be left on or blocked by kernel.
    /// Always powers down the bus unless blocked by kernel.
    ///
    /// Only available to the process that had borrowed the access.
    fn return_i2c_dev_access(&mut self) -> Result<(), ReturnError>;

    /// Subscribe to interrupts.
    ///
    /// This returns a socket file descriptor that only receives one byte packets on interrupts for
    /// this TOH. The sending end of the socket is closed when TOH is disconnected.
    ///
    /// Calling this does not affect device power. This can be called multiple times by different
    /// callers.
    fn subscribe_interrupts(&mut self) -> Result<OwnedFd, SubscribeError>;
}

/// Proxy trait for `org.sailfishos.tohd1.I2cDevice` interface.
#[proxy(
    interface = "org.sailfishos.tohd1.I2cDevice",
    default_service = "org.sailfishos.tohd1"
)]
pub trait I2cDevice {
    #[zbus(property)]
    fn address(&self) -> fdo::Result<u8>;

    #[zbus(property)]
    fn name(&self) -> fdo::Result<String>;
}

/// Proxy trait for `org.sailfishos.tohd1.I3cDevice` interface.
#[proxy(
    interface = "org.sailfishos.tohd1.I3cDevice",
    default_service = "org.sailfishos.tohd1"
)]
pub trait I3cDevice {
    #[zbus(property)]
    fn dynamic_address(&self) -> fdo::Result<u8>;

    #[zbus(property)]
    fn bcr(&self) -> fdo::Result<u8>;

    #[zbus(property)]
    fn dcr(&self) -> fdo::Result<u8>;

    #[zbus(property)]
    fn provisional_id(&self) -> fdo::Result<u64>;
}
