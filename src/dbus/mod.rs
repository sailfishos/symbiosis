// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! D-Bus specific stuff.

pub mod error;
mod proxy;
pub mod server;

pub use proxy::I2cDeviceProxy;
pub use proxy::I2cDeviceProxyBlocking;
pub use proxy::I3cDeviceProxy;
pub use proxy::I3cDeviceProxyBlocking;
pub use proxy::TohProxy;
pub use proxy::TohProxyBlocking;
