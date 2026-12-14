// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! Bus control.

#[allow(clippy::module_inception)]
mod bus;
mod devices;
mod i2c;
mod i3c;

pub use bus::*;
pub use i2c::*;
pub use i3c::*;

// TOH I3C/I²C bus has address 11d00000
pub(crate) const BUS_PATH: &str = "/sys/devices/platform/soc/11d00000.i2c";
