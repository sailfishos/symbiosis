// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

#![allow(unused)]

//! NXP P3T17550P temparature sensor code.

pub use crate::config::*;
use num_enum::IntoPrimitive;
use std::io::{self, Read, Write};
use std::num::TryFromIntError;
use symbiosis::i2cdev::{I2cDev, TransactionType};
use thiserror::Error;

const TEMPERATURE_MULTIPLIER: f64 = 0.0625;

#[derive(IntoPrimitive, Copy, Clone, Debug)]
#[repr(u8)]
enum TempRegister {
    Measurement = 0,
    LowLimit = 2,
    HighLimit = 3,
}

#[derive(IntoPrimitive, Copy, Clone, Debug)]
#[repr(u8)]
enum LimitRegister {
    Low = 2,
    High = 3,
}

pub struct Sensor<'dev> {
    dev: &'dev mut I2cDev,
}

#[derive(Default, Debug)]
struct Temperature([u8; 2]);

impl From<Temperature> for f64 {
    fn from(temp: Temperature) -> Self {
        let value = i16::from_be_bytes(temp.0) / 16;
        value as f64 * TEMPERATURE_MULTIPLIER
    }
}

impl TryFrom<f64> for Temperature {
    type Error = TryFromIntError;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        let value = i16::try_from((value / TEMPERATURE_MULTIPLIER) as i64)? * 16;
        Ok(Temperature(value.to_be_bytes()))
    }
}

#[derive(Debug, Error)]
pub enum LimitError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Conversion(#[from] TryFromIntError),
}

impl<'dev> Sensor<'dev> {
    pub fn new(dev: &'dev mut I2cDev, address: u8) -> io::Result<Self> {
        dev.set_target_address(address.into())?;
        Ok(Self { dev })
    }

    pub fn use_i3c_transfers(&mut self) -> io::Result<()> {
        if !self.dev.check_i3c_availability()? {
            Err(io::Error::other(
                "I3C transfers were requested but they are not available",
            ))
        } else {
            self.dev.set_transaction_type(TransactionType::I3c)
        }
    }

    fn read_temp_register(&mut self, register: TempRegister) -> io::Result<Temperature> {
        let input = [register.into()];
        self.dev.write_all(&input)?;
        let mut output = Temperature::default();
        self.dev.read_exact(&mut output.0)?;
        Ok(output)
    }

    fn write_limit(&mut self, register: LimitRegister, value: Temperature) -> io::Result<()> {
        let input = [register.into(), value.0[0], value.0[1]];
        self.dev.write_all(&input)?;
        Ok(())
    }

    fn read_configuration(&mut self) -> io::Result<Configuration> {
        let input = [1];
        self.dev.write_all(&input)?;
        let mut output = Configuration::default();
        self.dev.read_exact(&mut output.0)?;
        Ok(output)
    }

    fn write_configuration(&mut self, config: Configuration) -> io::Result<()> {
        let input = [1, config.0[0]];
        self.dev.write_all(&input)?;
        Ok(())
    }

    pub fn read_temperature(&mut self) -> io::Result<f64> {
        let value = self.read_temp_register(TempRegister::Measurement)?;
        Ok(value.into())
    }

    pub fn read_low_limit(&mut self) -> io::Result<f64> {
        let value = self.read_temp_register(TempRegister::LowLimit)?;
        Ok(value.into())
    }

    pub fn read_high_limit(&mut self) -> io::Result<f64> {
        let value = self.read_temp_register(TempRegister::HighLimit)?;
        Ok(value.into())
    }

    pub fn set_low_limit(&mut self, limit: f64) -> Result<(), LimitError> {
        Ok(self.write_limit(LimitRegister::Low, limit.try_into()?)?)
    }

    pub fn set_high_limit(&mut self, limit: f64) -> Result<(), LimitError> {
        Ok(self.write_limit(LimitRegister::High, limit.try_into()?)?)
    }

    pub fn adjust_configuration<F: FnOnce(&mut Configuration)>(&mut self, f: F) -> io::Result<()> {
        let mut conf = self.read_configuration()?;
        f(&mut conf);
        self.write_configuration(conf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_temperature_conversion() {
        // All test values are taken from P3T17550P datasheet
        assert_eq!(f64::from(Temperature([0x4B, 0x00])), 75.0);
        assert_eq!(f64::from(Temperature([0xE7, 0x00])), -25.0);
        assert_eq!(f64::from(Temperature([0x7F, 0xF0])), 127.9375);
        assert_eq!(f64::from(Temperature([0x7F, 0x00])), 127.0);
        assert_eq!(f64::from(Temperature([0x64, 0x00])), 100.0);
        assert_eq!(f64::from(Temperature([0x50, 0x00])), 80.0);
        assert_eq!(f64::from(Temperature([0x32, 0x00])), 50.0);
        assert_eq!(f64::from(Temperature([0x19, 0x00])), 25.0);
        assert_eq!(f64::from(Temperature([0x00, 0x40])), 0.25);
        assert_eq!(f64::from(Temperature([0x00, 0x00])), 0.0);
        assert_eq!(f64::from(Temperature([0xFF, 0xC0])), -0.25);
        assert_eq!(f64::from(Temperature([0xD8, 0x00])), -40.0);
    }
}
