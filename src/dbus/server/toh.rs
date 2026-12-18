// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! Toh inferface.

use super::borrow::*;
use super::device::DevicesHandle;
use super::subscribe::*;
use crate::{
    back_cover::{InterruptReceiver, Target},
    dbus::error::*,
    i2cdev::I2cDev,
    toh::{config::Permissions, Info},
};
use std::collections::HashMap;
use std::os::fd::AsFd;
use std::path::Path;
use thiserror::Error;
use zbus::{fdo::DBusProxy, interface, message::Header, Connection, InterfaceRef, ObjectServer};
use zvariant::{Fd, Optional, OwnedValue};

/// Publish error.
#[derive(Debug, Error)]
pub enum PublishError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("ZBus error: {0}")]
    ZBus(#[from] zbus::Error),
}

/// Unpublish error.
#[derive(Error)]
#[error("Unpublishing error: {1}")]
pub struct UnpublishError(pub InterfaceRef<Toh>, pub Box<zbus::Error>);

impl std::fmt::Debug for UnpublishError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> Result<(), std::fmt::Error> {
        f.debug_tuple("UnpublishError")
            .field(&"Toh")
            .field(&self.1)
            .finish()
    }
}

/// Handle to unpublish [`Toh`] and devices from D-Bus.
pub struct TohHandle<'path, 'os> {
    base_path: &'path Path,
    object_server: &'os ObjectServer,
    devices: Option<DevicesHandle>,
}

impl<'path, 'os> TohHandle<'path, 'os> {
    /// Unpublish [`Toh`] on D-Bus.
    ///
    /// Panics if [`Toh`] has been removed from the bus some other way.
    pub async fn unpublish(self) -> std::result::Result<InterfaceRef<Toh>, UnpublishError> {
        let path = self.base_path.join("toh");
        let toh = self
            .object_server
            .interface::<_, Toh>(path.as_os_str().as_encoded_bytes())
            .await
            .expect("The path exists.");

        // Unpublish all and then handle errors.
        let devices_result = match self.devices {
            Some(devices) => {
                devices
                    .unpublish(self.object_server, &self.base_path.join("bus"))
                    .await
            }
            None => Ok(()),
        };
        match self
            .object_server
            .remove::<Toh, _>(path.as_os_str().as_encoded_bytes())
            .await
            .and(devices_result)
        {
            Ok(_) => Ok(toh),
            Err(error) => Err(UnpublishError(toh, Box::new(error))),
        }
    }
}

/// Representation of TOH on D-Bus.
pub struct Toh {
    info: Info,
    permissions: Permissions,
    subscribers: Subscribers,
    watcher: Option<LoanWatcher>,
}

impl Toh {
    /// Create new representation from [TOH info](`Info`).
    pub fn new(info: Info, permissions: Permissions, receiver: InterruptReceiver) -> Self {
        Self {
            info,
            permissions,
            subscribers: Subscribers::new(receiver),
            watcher: None,
        }
    }

    /// Abort watcher and end loan.
    pub async fn abort_watcher(&mut self) {
        if let Some(watcher) = self.watcher.take() {
            watcher.take_loan_and_abort().await.map(Loan::end);
        }
    }

    /// Abort and join the subscribers background task.
    pub async fn abort_subscribers(&mut self) {
        self.subscribers.abort().await;
    }

    /// Finish all work on [`Toh`].
    ///
    /// Abort watcher, end loan and join handler tasks.
    ///
    /// This is to be used when TOH is removed from device.
    pub async fn finish(&mut self) {
        self.abort_watcher().await;
        self.abort_subscribers().await;
    }

    /// Publish [`Toh`] on D-Bus.
    pub async fn publish<'path, 'os>(
        self,
        base_path: &'path Path,
        object_server: &'os ObjectServer,
        targets: Option<Vec<Target>>,
    ) -> std::result::Result<TohHandle<'path, 'os>, PublishError> {
        // XXX: Check if all the targets appear at once
        object_server
            .at(base_path.join("toh").as_os_str().as_encoded_bytes(), self)
            .await?;
        let devices = if let Some(targets) = targets {
            Some(DevicesHandle::publish(targets, object_server, &base_path.join("bus")).await?)
        } else {
            None
        };
        Ok(TohHandle {
            base_path,
            object_server,
            devices,
        })
    }

    async fn lend_i2c_dev(
        &mut self,
        leave_power_on: Option<bool>,
        header: Header<'_>,
        connection: &Connection,
    ) -> Result<Fd<'static>, BorrowError> {
        let sender = header.sender().ok_or(BorrowError::NoSender)?.to_owned();
        let proxy = DBusProxy::new(connection).await?;
        // First check if we have already lent the access.
        if let Some(watcher) = &self.watcher {
            if let Some(owner) = watcher.owner().await {
                if proxy.name_has_owner(owner.into()).await? {
                    // Already borrowed to a process and access has not been revoken.
                    return Err(BorrowError::AlreadyBorrowed);
                }
            }
        }
        // This needs to take care of the possible previous loan in case we are not lending again.
        let previous_loan = if let Some(watcher) = self.watcher.take() {
            // Technically we should not need to deal with this here as watcher should have always
            // taken care of this already. Allowing reborrow to the same process could change that
            // though.
            watcher.take_loan_and_abort().await
        } else {
            None
        };
        let creds = proxy
            .get_connection_credentials(sender.clone().into())
            .await?;
        // NB: We cannot use creds.unix_group_ids() because D-Bus does not populate it
        let ok = if creds.unix_user_id().ok_or(BorrowError::NoUid)? == 0 {
            // Root is always okay
            true
        } else {
            let pid: i32 = creds
                .process_id()
                .expect("Process ID is available on Linux")
                .try_into()
                .expect("Process ID fits into i32 as it is lower than 4194304");
            self.permissions.is_allowed_for_i2c_dev(pid)?
        };
        if ok {
            let fd = I2cDev::toh_dev()?.as_fd().try_clone_to_owned()?;
            log::debug!("Lending access to {sender}");
            self.watcher = Some(
                LoanWatcher::new(
                    proxy,
                    sender,
                    !leave_power_on.unwrap_or_else(|| self.info.leave_power_on.unwrap_or(false)),
                )
                .await?,
            );
            Ok(Fd::Owned(fd))
        } else {
            if let Some(loan) = previous_loan {
                if let Err(error) = loan.end() {
                    log::warn!("Failed to turn off power after loan: {error}");
                }
            }
            Err(BorrowError::AccessDenied)
        }
    }
}

#[interface(name = "org.sailfishos.tohd1.Toh")]
impl Toh {
    #[zbus(property)]
    fn vendor_id(&self) -> u16 {
        self.info.vendor_id
    }

    #[zbus(property)]
    fn product_id(&self) -> u16 {
        self.info.product_id
    }

    #[zbus(property)]
    fn schema_version(&self) -> Optional<u8> {
        self.info.schema_version.into()
    }

    #[zbus(property)]
    fn serial_number(&self) -> Optional<String> {
        self.info.serial_number.clone().into()
    }

    #[zbus(property)]
    fn vendor_name(&self) -> Optional<String> {
        self.info.vendor_name.clone().into()
    }

    #[zbus(property)]
    fn product_name(&self) -> Optional<String> {
        self.info.product_name.clone().into()
    }

    #[zbus(property)]
    fn vendor_website(&self) -> Optional<String> {
        self.info.vendor_website.clone().into()
    }

    #[zbus(property)]
    fn product_website(&self) -> Optional<String> {
        self.info.product_website.clone().into()
    }

    #[zbus(property)]
    fn leave_power_on(&self) -> Optional<bool> {
        self.info.leave_power_on.into()
    }

    #[zbus(property)]
    fn power_input_toh(&self) -> Optional<bool> {
        self.info.power_input_toh.into()
    }

    #[zbus(property)]
    fn firmware_version(&self) -> Optional<String> {
        self.info.fw_version.clone().into()
    }

    #[zbus(property)]
    fn revision(&self) -> Optional<u16> {
        self.info.revision.into()
    }

    #[zbus(property)]
    fn extra_data(&self) -> HashMap<String, OwnedValue> {
        self.info
            .extra
            .iter()
            .filter_map(|(k, v)| Some((k, v.try_into_dbus_lossy().ok()?)))
            .map(|(k, v)| {
                (
                    k.clone(),
                    v.try_to_owned().expect("None of the values is an fd here"),
                )
            })
            .collect::<HashMap<_, _>>()
    }

    // NB: Semantics of these methods will be refined when the implementation progresses.

    /// Borrow i2c-dev access to the I²C bus.
    ///
    /// Also powers up the TOH if it was powered down.
    ///
    /// This will only succeed if the caller is root or its executable is allowed in TOH
    /// configuration.
    async fn borrow_i2c_dev_access(
        &mut self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<Fd<'static>, BorrowError> {
        self.lend_i2c_dev(None, header, connection).await
    }

    /// Borrow i2c-dev access to the I²C bus.
    ///
    /// Set `leave_power_on` to `true` if you want the power to stay on after returning the access.
    ///
    /// See also [`borrow_i2c_dev_access`](Self::borrow_i2c_dev_access).
    async fn borrow_i2c_dev_access_with_power(
        &mut self,
        leave_power_on: bool,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<Fd<'static>, BorrowError> {
        self.lend_i2c_dev(Some(leave_power_on), header, connection)
            .await
    }

    /// Return i2c-dev access to the I²C bus.
    ///
    /// Also powers down the TOH unless power was requested to be left on or blocked by kernel.
    /// Always powers down the bus unless blocked by kernel.
    ///
    /// Only available to the process that had borrowed the access.
    async fn return_i2c_dev_access(
        &mut self,
        #[zbus(header)] header: Header<'_>,
    ) -> Result<(), ReturnError> {
        let sender = header.sender().ok_or(ReturnError::NoSender)?;
        if let Some(watcher) = &self.watcher {
            if let Some(result) = watcher.end_loan_on_match(sender).await {
                self.watcher
                    .take()
                    .expect("There is a watcher")
                    .abort()
                    .await;
                return result.map_err(|e| e.into());
            }
        }
        Err(ReturnError::NoLoan)
    }

    /// Subscribe to interrupts.
    ///
    /// This returns a socket file descriptor that only receives one byte packets on interrupts for
    /// this TOH. The sending end of the socket is closed when TOH is disconnected.
    ///
    /// Calling this does not affect device power. This can be called multiple times by different
    /// callers.
    async fn subscribe_interrupts(
        &mut self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<Fd<'static>, SubscribeError> {
        let sender = header.sender().ok_or(SubscribeError::NoSender)?.to_owned();
        let proxy = DBusProxy::new(connection).await?;
        let creds = proxy
            .get_connection_credentials(sender.clone().into())
            .await?;
        let ok = if creds.unix_user_id().ok_or(SubscribeError::NoUid)? == 0 {
            // Root is always okay.
            true
        } else {
            let pid: i32 = creds
                .process_id()
                .expect("Process ID is available on Linux")
                .try_into()
                .expect("Process ID fits into i32 as it is lower than 4194304");
            self.permissions.is_allowed_for_interrupts(pid)?
        };
        if ok {
            let subscription = self.subscribers.create_subscription().await?;
            Ok(Fd::Owned(subscription.0))
        } else {
            Err(SubscribeError::AccessDenied)
        }
    }
}
