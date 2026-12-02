// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

#![allow(unused)]

//! NXP P3T17550P configuration register code.

use num_enum::IntoPrimitive;

#[derive(Default, Debug, Clone, Copy)]
pub struct Configuration(pub(crate) [u8; 1]);

#[derive(IntoPrimitive, Copy, Clone, Debug)]
#[repr(u8)]
enum ConfBits {
    ShutdownMode = (1 << 0),
    ThermostatMode = (1 << 1),
    Polarity = (1 << 2),
    FaultQueue0 = (1 << 3),
    FaultQueue1 = (1 << 4),
    ConversionTime0 = (1 << 5),
    ConversionTime1 = (1 << 6),
    OneShot = (1 << 7),
}

#[derive(Debug, Clone, Copy)]
pub enum ShutdownMode {
    Shutdown,
    Continuous,
}

#[derive(Debug, Clone, Copy)]
pub enum ThermostatMode {
    Interrupt,
    Comparator,
}

#[derive(Debug, Clone, Copy)]
pub enum Polarity {
    ActiveLow,
    ActiveHigh,
}

#[derive(Debug, Clone, Copy)]
pub enum Faults {
    One,
    Two,
    Four,
    Six,
}

impl Faults {
    fn to_bits(self) -> u8 {
        use ConfBits::*;
        use Faults::*;
        match self {
            One => 0,
            Two => FaultQueue0.into(),
            Four => FaultQueue1.into(),
            Six => u8::from(FaultQueue1) | u8::from(FaultQueue0),
        }
    }

    fn from_bits(bits: u8) -> Self {
        use ConfBits::*;
        use Faults::*;
        match (
            bits & u8::from(FaultQueue1) > 0,
            bits & u8::from(FaultQueue0) > 0,
        ) {
            (false, false) => One,
            (false, true) => Two,
            (true, false) => Four,
            (true, true) => Six,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum ConversionTime {
    /// 27.5 ms
    T27Ms5,
    /// 55 ms
    T55Ms,
    /// 110 ms
    T110Ms,
    /// 220 ms
    T220Ms,
}

impl ConversionTime {
    fn to_bits(self) -> u8 {
        use ConfBits::*;
        use ConversionTime::*;
        match self {
            T27Ms5 => 0,
            T55Ms => ConversionTime0.into(),
            T110Ms => ConversionTime1.into(),
            T220Ms => u8::from(ConversionTime1) | u8::from(ConversionTime0),
        }
    }

    fn from_bits(bits: u8) -> Self {
        use ConfBits::*;
        use ConversionTime::*;
        match (
            bits & u8::from(ConversionTime1) > 0,
            bits & u8::from(ConversionTime0) > 0,
        ) {
            (false, false) => T27Ms5,
            (false, true) => T55Ms,
            (true, false) => T110Ms,
            (true, true) => T220Ms,
        }
    }
}

impl Configuration {
    pub fn shutdown_mode(&self) -> ShutdownMode {
        use ShutdownMode::*;
        if self.0[0] & u8::from(ConfBits::ShutdownMode) > 0 {
            Shutdown
        } else {
            Continuous
        }
    }

    pub fn set_shutdown_mode(&mut self, mode: ShutdownMode) {
        use ShutdownMode::*;
        let bits = u8::from(ConfBits::ShutdownMode);
        match mode {
            Shutdown => self.0[0] |= bits,
            Continuous => self.0[0] &= !bits,
        }
    }

    pub fn thermostat_mode(&self) -> ThermostatMode {
        use ThermostatMode::*;
        if self.0[0] & u8::from(ConfBits::ThermostatMode) > 0 {
            Interrupt
        } else {
            Comparator
        }
    }

    pub fn set_thermostat_mode(&mut self, mode: ThermostatMode) {
        use ThermostatMode::*;
        let bits = u8::from(ConfBits::ThermostatMode);
        match mode {
            Interrupt => self.0[0] |= bits,
            Comparator => self.0[0] &= !bits,
        }
    }

    pub fn polarity(&self) -> Polarity {
        use Polarity::*;
        if self.0[0] & u8::from(ConfBits::Polarity) > 0 {
            ActiveHigh
        } else {
            ActiveLow
        }
    }

    pub fn set_polarity(&mut self, polarity: Polarity) {
        use Polarity::*;
        let bits = u8::from(ConfBits::Polarity);
        match polarity {
            ActiveHigh => self.0[0] |= bits,
            ActiveLow => self.0[0] &= !bits,
        }
    }

    pub fn faults(&mut self) -> Faults {
        let bits = self.0[0] & !(u8::from(ConfBits::FaultQueue0) | u8::from(ConfBits::FaultQueue1));
        Faults::from_bits(bits)
    }

    pub fn set_faults(&mut self, faults: Faults) {
        self.0[0] &= !(u8::from(ConfBits::FaultQueue0) | u8::from(ConfBits::FaultQueue1));
        self.0[0] |= faults.to_bits();
    }

    pub fn conversion_time(&mut self) -> ConversionTime {
        let bits = self.0[0]
            & !(u8::from(ConfBits::ConversionTime0) | u8::from(ConfBits::ConversionTime1));
        ConversionTime::from_bits(bits)
    }

    pub fn set_conversion_time(&mut self, conversion_time: ConversionTime) {
        self.0[0] &= !(u8::from(ConfBits::ConversionTime0) | u8::from(ConfBits::ConversionTime1));
        self.0[0] |= conversion_time.to_bits();
    }

    pub fn one_shot(&mut self) -> bool {
        self.0[0] & u8::from(ConfBits::OneShot) > 0
    }

    pub fn set_one_shot(&mut self, enabled: bool) {
        let bits = u8::from(ConfBits::OneShot);
        if enabled {
            self.0[0] |= bits
        } else {
            self.0[0] &= !bits
        }
    }
}
