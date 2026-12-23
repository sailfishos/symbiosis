// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! Access to TOH through `org.sailfishos.tohd1`.

use super::*;
use crate::{
    dbus::{I2cDeviceProxy, I3cDeviceProxy, TohProxy},
    errors::ExtraValueConversionError,
    i2cdev::I2cDev,
    power::Power,
};
use async_trait::async_trait;
use futures::future::BoxFuture;
use std::collections::BTreeMap;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream as StdUnixStream;
use thiserror::Error;
use tokio::net::UnixStream;
use zbus::{
    fdo::{Error as DBusError, ObjectManagerProxy, PeerProxy},
    Connection,
};
use zvariant::OwnedObjectPath;

/// Common error.
#[derive(Debug, Error)]
pub enum CommonError {
    /// TOH object is not present.
    ///
    /// This could mean that TOH is disconnected or is of an unsupported type.
    #[error("TOH is not present or is of an unsupported type")]
    Disconnected,
    /// The D-Bus service was not found.
    ///
    /// This likely means that the daemon is not running.
    #[error("TOH daemon is not running")]
    DaemonNotRunning,
    /// D-Bus error happened.
    #[error("D-Bus error: {0}")]
    DBus(DBusError),
}

impl From<DBusError> for CommonError {
    fn from(error: DBusError) -> Self {
        match error {
            DBusError::UnknownObject(..) => Self::Disconnected,
            DBusError::ServiceUnknown(..) => Self::DaemonNotRunning,
            other => Self::DBus(other),
        }
    }
}

impl From<zbus::Error> for CommonError {
    fn from(error: zbus::Error) -> Self {
        DBusError::from(error).into()
    }
}

/// Error while fetching TOH info.
#[derive(Debug, Error)]
pub enum FetchingInfoError {
    /// Common error happened.
    #[error(transparent)]
    Common(CommonError),
    /// Conversion error happened.
    #[error("Conversion error: {0}")]
    Conversion(#[from] ExtraValueConversionError),
}

impl From<DBusError> for FetchingInfoError {
    fn from(error: DBusError) -> Self {
        Self::Common(error.into())
    }
}

/// Error while trying to access i2c-dev device.
#[derive(Debug, Error)]
pub enum AccessError<T> {
    /// Common error happened while borrowing the device.
    #[error(transparent)]
    CommonErrorOnBorrow(CommonError),
    /// Error while borrowing the device.
    #[error("Borrowing failed: {0}")]
    Borrow(BorrowError),
    /// IO error with the device.
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
    /// Common error happened while returning the device.
    #[error("{1}")]
    CommonErrorOnReturn(T, CommonError),
    /// Error while returning the device.
    #[error("Returning failed: {1}")]
    Return(T, ReturnError),
}

impl<T> From<BorrowError> for AccessError<T> {
    fn from(error: BorrowError) -> Self {
        match error {
            BorrowError::ZBus(error) => Self::CommonErrorOnBorrow(error.into()),
            other => Self::Borrow(other),
        }
    }
}

impl<T> From<(ReturnError, T)> for AccessError<T> {
    fn from((error, value): (ReturnError, T)) -> Self {
        match error {
            ReturnError::ZBus(error) => Self::CommonErrorOnReturn(value, error.into()),
            other => Self::Return(value, other),
        }
    }
}

/// Target device on bus.
#[derive(Debug)]
pub struct Target<'conn> {
    object_path: OwnedObjectPath,
    connection: &'conn Connection,
}

impl<'conn> std::fmt::Display for Target<'conn> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Target at {}", self.object_path)
    }
}

impl<'conn> Target<'conn> {
    /// Return the proxy for `org.sailfishos.tohd1.I2cDevice` interface.
    ///
    /// Returns `None` if the target is not I²C target.
    pub async fn i2c_device(&self) -> Result<Option<I2cDeviceProxy<'_>>, zbus::Error> {
        match I2cDeviceProxy::builder(self.connection)
            .path(&self.object_path)?
            .build()
            .await
        {
            Ok(proxy) => Ok(Some(proxy)),
            Err(zbus::Error::FDO(error)) if matches!(*error, DBusError::UnknownInterface(_)) => {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// Return the proxy for `org.sailfishos.tohd1.I3cDevice` interface.
    ///
    /// Returns `None` if the target is not I3C target.
    pub async fn i3c_device(&self) -> Result<Option<I3cDeviceProxy<'_>>, zbus::Error> {
        match I3cDeviceProxy::builder(self.connection)
            .path(&self.object_path)?
            .build()
            .await
        {
            Ok(proxy) => Ok(Some(proxy)),
            Err(zbus::Error::FDO(error)) if matches!(*error, DBusError::UnknownInterface(_)) => {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
}

/// Client side implementation.
///
/// Uses D-Bus to communicate with TOH daemon.
#[derive(Debug)]
pub struct Toh<'proxy> {
    toh: TohProxy<'proxy>,
}

impl<'proxy> Toh<'proxy> {
    /// Create new instance.
    pub async fn new() -> Result<Self, zbus::Error> {
        let connection = Connection::system().await?;
        let toh = TohProxy::new(&connection).await?;
        Ok(Self { toh })
    }

    /// Get TohProxy instance.
    pub fn toh_proxy(&self) -> &TohProxy<'proxy> {
        &self.toh
    }

    // Nightly feature async_fn_traits would allow using AsyncFnOnce instead and avoid boxing and
    // pinning.
    /// Access i2c-dev device temporarily.
    pub async fn access_i2c_dev<T, F>(&mut self, f: F) -> Result<T, AccessError<T>>
    where
        F: for<'dev> FnOnce(&'dev mut I2cDev) -> BoxFuture<'dev, T>,
    {
        let fd = self.toh.borrow_i2c_dev_access().await?;
        let mut dev = I2cDev::from_fd(fd.into())?;
        let result = f(&mut dev).await;
        if let Err(error) = self.toh.return_i2c_dev_access().await {
            Err(AccessError::from((error, result)))
        } else {
            Ok(result)
        }
    }

    /// Access i2c-dev device temporarily and select whether to leave power on.
    pub async fn access_i2c_dev_with_power<T, F>(
        &mut self,
        leave_power_on: bool,
        f: F,
    ) -> Result<T, AccessError<T>>
    where
        F: for<'dev> FnOnce(&'dev mut I2cDev) -> BoxFuture<'dev, T>,
    {
        let fd = self
            .toh
            .borrow_i2c_dev_access_with_power(leave_power_on)
            .await?;
        let mut dev = I2cDev::from_fd(fd.into())?;
        let result = f(&mut dev).await;
        if let Err(error) = self.toh.return_i2c_dev_access().await {
            Err(AccessError::from((error, result)))
        } else {
            Ok(result)
        }
    }

    /// List targets on TOH bus.
    pub async fn list_targets(&self) -> Result<Vec<Target<'_>>, DBusError> {
        let connection = self.toh.as_ref().connection();
        let proxy = ObjectManagerProxy::new(
            connection,
            self.toh.as_ref().destination().clone().into_owned(),
            "/org/sailfishos/tohd1",
        )
        .await?;
        let mut targets: Vec<_> = proxy
            .get_managed_objects()
            .await?
            .keys()
            .filter(|object_path| {
                object_path.len() == "/org/sailfishos/tohd1/bus/i2c/0000".len()
                    && (object_path.starts_with("/org/sailfishos/tohd1/bus/i2c/")
                        || object_path.starts_with("/org/sailfishos/tohd1/bus/i3c/"))
            })
            .cloned()
            .map(|object_path| Target {
                object_path,
                connection,
            })
            .collect();
        targets.sort_by(|a, b| {
            let (_, a) = a.object_path.rsplit_once('/').expect("'/' is there");
            let (_, b) = b.object_path.rsplit_once('/').expect("'/' is there");
            a.cmp(b)
        });
        Ok(targets)
    }

    async fn fetch_info(&self) -> Result<Info, FetchingInfoError> {
        // TODO: Make sure all properties have been fetched to avoid many D-Bus calls
        // TODO: How do we check that if the D-Bus object disappears that the info is still
        // current?! Is there some stream we could listen to here?

        let fw_version = self.toh.firmware_version().await.unwrap_or_default().into();
        let revision = self.toh.revision().await.unwrap_or_default().into();

        Ok(
            Info {
                vendor_id: self.toh.vendor_id().await?,
                product_id: self.toh.product_id().await?,
                schema_version: self.toh.schema_version().await?.into(),
                serial_number: self.toh.serial_number().await?.into(),
                vendor_name: self.toh.vendor_name().await?.into(),
                product_name: self.toh.product_name().await?.into(),
                vendor_website: self.toh.vendor_website().await?.into(),
                product_website: self.toh.product_website().await?.into(),
                leave_power_on: self.toh.leave_power_on().await?.into(),
                power_input_toh: self.toh.power_input_toh().await?.into(),
                fw_version,
                revision,
                extra:
                    self.toh
                        .extra_data()
                        .await?
                        .into_iter()
                        .map(|(key, value)| Ok((key, (&*value).try_into()?)))
                        .collect::<std::result::Result<
                            BTreeMap<String, ExtraValue>,
                            ExtraValueConversionError,
                        >>()?,
            },
        )
    }
}

#[async_trait]
impl<'proxy> IsPowered for &Toh<'proxy> {
    type Error = io::Error;
    async fn is_powered(&mut self) -> Result<bool, Self::Error> {
        Power::read_only()?.is_powered()
    }
}

#[async_trait]
impl<'proxy> IsPresent for &Toh<'proxy> {
    type Error = DBusError;
    async fn is_present(&mut self) -> Result<bool, Self::Error> {
        let peer = PeerProxy::new(
            self.toh.as_ref().connection(),
            self.toh.as_ref().destination().clone().into_owned(),
            self.toh.as_ref().path().clone().into_owned(),
        )
        .await?;
        match peer.ping().await {
            Ok(_) => Ok(true),
            Err(DBusError::UnknownObject(_)) => Ok(false),
            Err(error) => Err(error),
        }
    }
}

#[async_trait]
impl<'proxy> Detect for &Toh<'proxy> {
    type Error = FetchingInfoError;

    async fn detect(&mut self) -> Result<Option<Info>, Self::Error> {
        match self.fetch_info().await {
            Ok(info) => Ok(Some(info)),
            Err(FetchingInfoError::Common(CommonError::Disconnected)) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

/// Subscription to TOH interrupts.
///
/// This allows to wait for interrupts on the connected TOH.
#[derive(Debug)]
pub struct InterruptSubscription {
    stream: UnixStream,
}

/// Error while trying to subscribe to interrupts.
#[derive(Debug, Error)]
pub enum SubscribeInterruptsError {
    /// Common error happened.
    #[error(transparent)]
    Common(#[from] CommonError),
    /// Subscribing error happened.
    #[error("Subscribe error: {0}")]
    Subscribe(SubscribeError),
    /// IO error with the file descriptor.
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
}

impl From<SubscribeError> for SubscribeInterruptsError {
    fn from(error: SubscribeError) -> Self {
        if let SubscribeError::ZBus(error) = error {
            Self::Common(error.into())
        } else {
            Self::Subscribe(error)
        }
    }
}

#[async_trait]
impl<'proxy> SubscribeInterrupts for Toh<'proxy> {
    type Receiver = InterruptSubscription;
    type Error = SubscribeInterruptsError;

    async fn subscribe_interrupts(&mut self) -> Result<Self::Receiver, Self::Error> {
        let fd = self.toh.subscribe_interrupts().await?;
        let stream = StdUnixStream::from(OwnedFd::from(fd));
        stream.set_nonblocking(true)?;
        let stream = UnixStream::from_std(stream)?;
        Ok(InterruptSubscription { stream })
    }
}

/// Error while waiting for interrupts.
#[derive(Debug, Error)]
pub enum WaitInterruptError {
    /// TOH was disconnected.
    #[error("TOH disconnected")]
    Disconnected,
    /// IO error with the stream.
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
}

#[async_trait]
impl WaitInterrupt for InterruptSubscription {
    type Error = WaitInterruptError;

    async fn wait_interrupt(&mut self) -> Result<Interrupt, Self::Error> {
        self.stream.readable().await?;
        let mut buf = [0u8; 64];
        loop {
            match self.stream.try_read(&mut buf) {
                Ok(0) => return Err(WaitInterruptError::Disconnected),
                Ok(_) => {
                    // Read the stream until there is no more data.
                    continue;
                }
                Err(ref error) if error.kind() == io::ErrorKind::ConnectionReset => {
                    return Err(WaitInterruptError::Disconnected)
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    // No more data, return interrupt.
                    return Ok(Interrupt);
                }
                Err(error) => {
                    return Err(error.into());
                }
            }
        }
    }
}
