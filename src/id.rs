// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! ID pin handling, ADC and all that stuff.

use crate::attr::{Attribute, Read};
use derive_more::Into;
use std::io::{self, ErrorKind};
use std::ops::Sub;
use std::time::Duration;
use thiserror::Error;
use tokio::time::{interval, MissedTickBehavior};

pub(crate) const ADC_INTERVAL: Duration = Duration::from_millis(100);
const ADC_PATH: &str = "/sys/devices/platform/toh_connector/id_voltage_mv";

/// Identified TOH types according to read ADC value.
#[derive(Debug, Copy, Clone, PartialEq)]
pub enum TohId {
    /// Nominally 6.2kΩ resistor.
    R6k2,
    /// Nominally 10kΩ resistor.
    R10k,
    /// Nominally 15kΩ resistor.
    R15k,
    /// Unknown value resistor.
    Unknown,
    /// Resistor not present or value too high to detect.
    NotPresent,
}

/// Value read from ID pin ADC.
///
/// Convertible to `u16` for the inner value.
#[derive(Copy, Clone, Debug, Default, Ord, PartialOrd, PartialEq, Eq, Into)]
pub struct AdcValue(u16);

impl AdcValue {
    /// Whether TOH is present according to the value.
    ///
    /// Note that implementations should also observe interrupt pin.
    pub fn is_toh_present(&self) -> bool {
        (0..1750).contains(&self.0)
    }

    /// Identify the resistor in TOH.
    pub fn identify(&self) -> TohId {
        match self.0 {
            600..=799 => TohId::R6k2,
            800..=999 => TohId::R10k,
            1000..=1199 => TohId::R15k,
            1750.. => TohId::NotPresent,
            _ => TohId::Unknown,
        }
    }
}

impl From<AdcValue> for f64 {
    fn from(value: AdcValue) -> Self {
        value.0.into()
    }
}

impl Sub for AdcValue {
    type Output = i32;

    fn sub(self, rhs: Self) -> Self::Output {
        i32::from(self.0) - i32::from(rhs.0)
    }
}

/// Error during reading ADC multiple times.
#[derive(Debug, Error)]
pub enum AdcReadError {
    /// IO error while reading ADC.
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
    /// Inconsistent results.
    #[error("Inconsistent readings")]
    Inconsistent,
}

/// ID pin state.
pub struct Id {
    attr: Attribute<Read>,
}

impl Id {
    /// Create new ID pin state handler.
    ///
    /// This uses the device file directly.
    pub fn new() -> std::io::Result<Self> {
        Ok(Self {
            attr: Attribute::readable(ADC_PATH)?,
        })
    }

    /// Read the current ID pin state with ADC.
    pub fn read(&mut self) -> std::io::Result<AdcValue> {
        Ok(AdcValue(
            self.attr
                .read_to_string()?
                .trim_end()
                .parse::<u16>()
                .map_err(|err| io::Error::new(ErrorKind::InvalidData, err.to_string()))?,
        ))
    }

    /// Reads the ID pin state multiple times and return the median value.
    ///
    /// If the ADC does not give consistent values, this returns an error.
    ///
    /// The tolerance is defined as fraction of the median value and is compared to the difference
    /// of the minimum and maximum values.
    pub async fn read_with_tolerance(&mut self, tolerance: f64) -> Result<AdcValue, AdcReadError> {
        let mut values = [AdcValue::default(); 5];
        let mut interval = interval(ADC_INTERVAL);
        interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
        for value in &mut values {
            interval.tick().await;
            *value = self.read()?;
        }
        log::debug!("ADC readings: {values:?}");
        values.sort();
        let [min, _, median, _, max] = values;
        // If minimum and maximum differ too much, we consider ADC readings inconsistent.
        if f64::from(max - min) / f64::from(median) > tolerance {
            Err(AdcReadError::Inconsistent)
        } else {
            Ok(median)
        }
    }
}
