// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! TOH daemon D-Bus service supplementary parts.
//!
//! This implements reload handling.

use tokio::sync::{mpsc, oneshot};
use zbus::{fdo::DBusProxy, interface, message::Header, Connection, DBusError};

/// Reload error for D-Bus.
#[derive(DBusError, Debug)]
#[zbus(prefix = "org.sailfishos.tohd1")]
pub(crate) enum ReloadError {
    /// No sender in message header.
    NoSender,
    /// Getting DBus proxy failed.
    DBusProxyError,
    /// Error while fetching credentials.
    FetchCredentialsError,
    /// No uid in credentials returned by D-Bus.
    NoUid,
    /// Permission denied.
    PermissionDenied,
    /// Server is shutting down.
    ServerShutdown,
    /// TOH is not present.
    TohIsNotPresent,
    /// Reload failed.
    ReloadFailed,
    /// Internal errors or anything else.
    #[zbus(error)]
    ZBus(zbus::Error),
}

impl From<zbus::fdo::Error> for ReloadError {
    fn from(error: zbus::fdo::Error) -> Self {
        ReloadError::ZBus(error.into())
    }
}

impl From<oneshot::error::RecvError> for ReloadError {
    fn from(_error: oneshot::error::RecvError) -> Self {
        ReloadError::ServerShutdown
    }
}

struct Reload(oneshot::Sender<ReloadResult>);

impl Reload {
    fn solve(self) {
        let _ = self.0.send(ReloadResult::Reloaded);
    }

    fn toh_is_not_present(self) {
        let _ = self.0.send(ReloadResult::TohIsNotPresent);
    }
}

enum ReloadResult {
    Reloaded,
    TohIsNotPresent,
}

/// Pending reloads.
///
/// They can be solved into successful reloads or they can be dropped which fails all reloads.
pub(crate) struct PendingReloads {
    reloads: Vec<Reload>,
}

impl PendingReloads {
    /// Solve all pending reloads.
    ///
    /// Call this once TOH has been detected and configured.
    pub fn solve(&mut self) {
        for reload in self.reloads.drain(..) {
            reload.solve()
        }
    }
}

/// Reload waiter.
///
/// Manages pending reloads and waits for new reload calls.
pub(crate) struct ReloadWaiter {
    receiver: mpsc::UnboundedReceiver<Reload>,
    reloads: Vec<Reload>,
}

impl ReloadWaiter {
    fn new(receiver: mpsc::UnboundedReceiver<Reload>) -> Self {
        ReloadWaiter {
            receiver,
            reloads: Vec::default(),
        }
    }

    /// Take all pending reloads from the waiter.
    ///
    /// Those can be solved to return success or dropped for failure reply.
    pub fn take_reloads(&mut self) -> PendingReloads {
        let mut reloads = Vec::with_capacity(self.reloads.len());
        reloads.append(&mut self.reloads);
        PendingReloads { reloads }
    }

    /// Wait and handle reloads.
    pub async fn wait(&mut self) {
        if let Some(reload) = self.receiver.recv().await {
            log::debug!("Reloading...");
            self.reloads.push(reload);
        } else {
            log::error!("D-Bus service has been stopped");
        }
    }

    /// Wait and handle reloads when TOH is not present.
    pub async fn wait_not_present(&mut self) {
        if let Some(reload) = self.receiver.recv().await {
            // TODO: If reload is already in progress, should this push to self.reloads?
            reload.toh_is_not_present();
        } else {
            log::error!("D-Bus service has been stopped");
        }
    }
}

/// Represents `org.sailfishos.tohd1.Service` on D-Bus.
pub(crate) struct Service {
    sender: mpsc::UnboundedSender<Reload>,
}

impl Service {
    /// Create new instance with [`ReloadWaiter`].
    pub fn new() -> (Self, ReloadWaiter) {
        let (sender, receiver) = mpsc::unbounded_channel();
        (Self { sender }, ReloadWaiter::new(receiver))
    }
}

#[interface(name = "org.sailfishos.tohd1.Service")]
impl Service {
    async fn reload(
        &mut self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
    ) -> Result<(), ReloadError> {
        let sender = header.sender().ok_or(ReloadError::NoSender)?.to_owned();
        let proxy = DBusProxy::new(connection)
            .await
            .map_err(|_| ReloadError::DBusProxyError)?;
        let creds = proxy
            .get_connection_credentials(sender.into())
            .await
            .map_err(|_| ReloadError::FetchCredentialsError)?;
        if creds.unix_user_id().ok_or(ReloadError::NoUid)? == 0 {
            let (sender, receiver) = oneshot::channel();
            self.sender
                .send(Reload(sender))
                .map_err(|_| ReloadError::ServerShutdown)?;
            match receiver.await {
                Ok(ReloadResult::Reloaded) => Ok(()),
                Ok(ReloadResult::TohIsNotPresent) => Err(ReloadError::TohIsNotPresent),
                Err(_) => Err(ReloadError::ReloadFailed),
            }
        } else {
            Err(ReloadError::PermissionDenied)
        }
    }
}
