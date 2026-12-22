// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! TOH communication.
//!
//! Uses I²C and GPIO to talk with TOH.

use crate::bus::TohBus;
use crate::id::{AdcValue, Id, TohId, ADC_INTERVAL};
use crate::interrupt::{IntState, Interrupt as Int};
use crate::power::{self, Power, PowerStateRequestError};
use crate::toh::*;
use async_trait::async_trait;
use futures::future;
use std::convert::Infallible;
use std::io::{self, Read, Write};
use std::marker::PhantomData;
use std::pin::pin;
use std::time::Instant;
use thiserror::Error;
use tokio::{
    select,
    sync::watch,
    time::{sleep, sleep_until},
};

// Re-export for backwards compatibility.
pub use crate::id::AdcReadError;

// Difference that is considered acceptable for attached TOH ID pin ADC values.
const ACCEPTED_ADC_DIFFERENCE: f64 = 0.005; // 0.5 %

mod state {
    pub trait State {}
    pub trait Identifiable {}
    pub trait Powered {}

    /// TOH was not detected.
    ///
    /// Either it is not connected or it has not been checked.
    pub struct Detached {}

    /// TOH was found but it needs to be identified for detection.
    ///
    /// This is also the state that remains when TOH is not of a supported type.
    pub struct Attached {}

    /// Memory chip is readable with 8-bit data addressing.
    ///
    /// This is the variant that has a memory chip with small blocks (up to 256 bytes).
    pub struct Present256BBlocks {}

    /// Memory chip is readable with 16-bit data addressing.
    ///
    /// This is the variant that has a memory chip with large (up to 64 kibibyte) blocks.
    pub struct Present64kBBlocks {}

    /// No memory chip to read.
    pub struct PresentNoMemoryChip {}

    /// TOH has been identified and needs to be power cycled to identfy again.
    pub struct Identified {}

    impl State for Detached {}
    impl State for Attached {}
    impl State for Present256BBlocks {}
    impl State for Present64kBBlocks {}
    impl State for PresentNoMemoryChip {}
    impl State for Identified {}

    impl Identifiable for Present256BBlocks {}
    impl Identifiable for Present64kBBlocks {}
    impl Identifiable for PresentNoMemoryChip {}

    impl Powered for Present256BBlocks {}
    impl Powered for Present64kBBlocks {}
    impl Powered for PresentNoMemoryChip {}
    impl Powered for Identified {}
}

/// TOH implementation that talks via I²C and GPIO.
pub struct BackCover<P: state::State + std::marker::Send> {
    id: Id,
    int: Int,
    pwr: Power<power::ReadWrite>,
    bus: TohBus,
    channel: watch::Sender<Interrupt>,
    _state: PhantomData<P>,
}

/// TOH variants.
pub enum Variant {
    /// Unknown type of TOH attached.
    Attached(BackCover<state::Attached>),
    /// TOH with memory chip containing up to 256 byte blocks.
    With256BBlocks(BackCover<state::Present256BBlocks>),
    /// TOH with memory chip containing up to 64 kiB blocks.
    With64kBBlocks(BackCover<state::Present64kBBlocks>),
    /// TOH that does not have a memory chip.
    ///
    /// Use this only for development purposes. Identifies as 0:0 and sets leave power on to `true`.
    WithoutMemoryChip(BackCover<state::PresentNoMemoryChip>),
}

impl BackCover<state::Detached> {
    /// Create new instance from device files.
    ///
    /// Requires _root_ access and thus is mainly only good for the daemon.
    pub fn new() -> io::Result<Self> {
        // Let's reset the bus to the very basic state
        let mut bus = TohBus::new()?;
        bus.revoke()?;
        bus.i2c_bus()?.remove_all_targets()?;
        let mut pwr = Power::new()?;
        pwr.request_state(power::State::Off)?;

        Ok(Self {
            id: Id::new()?,
            int: Int::new()?,
            pwr,
            bus,
            channel: watch::Sender::new(Interrupt),
            _state: PhantomData,
        })
    }

    /// Wait for connecting TOH.
    ///
    /// Returns immediately if TOH is already connected.
    pub async fn wait_connect(mut self) -> io::Result<BackCover<state::Attached>> {
        self.int.watch(IntState::Low).await?;
        let BackCover {
            id,
            int,
            pwr,
            bus,
            channel,
            ..
        } = self;
        Ok(BackCover {
            id,
            int,
            pwr,
            bus,
            channel,
            _state: PhantomData,
        })
    }
}

/// Error when identifying back cover.
#[derive(Debug, Error)]
pub enum IdentificationError {
    /// IO error while identifying cover.
    ///
    /// This can happen when INT pin state is read again, or when power is enabled or disabled.
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
    /// IO error while reading ADC.
    #[error("IO error while reading ADC: {0}")]
    AdcIo(io::Error),
    /// Error while setting bus power.
    #[error("Power request error: {0}")]
    PowerStateRequest(#[from] PowerStateRequestError),
    /// Cover got removed before identification.
    #[error("Cover disconnected")]
    Disconnected,
    /// Badly seated back cover detected.
    ///
    /// In that case it is probably best to try again until cover is properly in place or removed.
    #[error("Cover is badly seated")]
    BadlySeated,
    /// ID resistor is not detected.
    ///
    /// In other words INT was low but ADC read as disconnected. This may be an intermittent error.
    #[error("ID resistor was not detected")]
    IdResistorNotDetected,
}

impl From<AdcReadError> for IdentificationError {
    fn from(error: AdcReadError) -> Self {
        use IdentificationError::*;
        match error {
            AdcReadError::Io(error) => AdcIo(error),
            AdcReadError::Inconsistent => BadlySeated,
        }
    }
}

mod id {
    use crate::id::TohId;

    pub trait IdResistor {
        const ID: TohId;
    }
}

impl id::IdResistor for BackCover<state::Detached> {
    const ID: TohId = TohId::NotPresent;
}

impl id::IdResistor for BackCover<state::Attached> {
    const ID: TohId = TohId::Unknown;
}

impl id::IdResistor for BackCover<state::Present256BBlocks> {
    const ID: TohId = TohId::R10k;
}

impl id::IdResistor for BackCover<state::Present64kBBlocks> {
    const ID: TohId = TohId::R15k;
}

impl id::IdResistor for BackCover<state::PresentNoMemoryChip> {
    const ID: TohId = TohId::R6k2;
}

impl id::IdResistor for BackCover<state::Identified> {
    const ID: TohId = TohId::Unknown;
}

impl<S: state::State + std::marker::Send> BackCover<S>
where
    BackCover<S>: id::IdResistor,
{
    /// Check whether the expected ID resistor is found.
    ///
    /// For states that know which resistor should be there, this checks the value to match that.
    /// If the state should have a resistor but the value is unknown, any resistor is accepted.
    /// If the state should not have a resistor, there is no expected resistor and this always
    /// returns false.
    ///
    /// This is mostly useful to check if TOH is still present when interrupt pin is high.
    fn is_expected_id_resistor_present(&mut self) -> io::Result<bool> {
        use id::IdResistor;
        Ok(match Self::ID {
            TohId::R6k2 | TohId::R10k | TohId::R15k => self.id.read()?.identify() == Self::ID,
            TohId::Unknown => self.id.read()?.is_toh_present(),
            TohId::NotPresent => false,
        })
    }

    /// Check whether the expected ID resistor is found but keep trying until the ADC values are
    /// consistent.
    ///
    /// This borrows [`Id`] directly so it can be used in a future while borrowing other parts of
    /// [`Self`].
    ///
    /// See also [`is_expected_id_resistor_present`](Self::is_expected_id_resistor_present).
    async fn check_id_pin_for_expected_resistor(id: &mut Id) -> io::Result<bool> {
        use id::IdResistor;
        if matches!(Self::ID, TohId::NotPresent) {
            Ok(false)
        } else {
            loop {
                let deadline = Instant::now() + (ADC_INTERVAL * 5);
                let value = match id.read_with_tolerance(ACCEPTED_ADC_DIFFERENCE).await {
                    Ok(value) => value,
                    Err(AdcReadError::Inconsistent) => {
                        // Wait a bit more until reading the ADC again.
                        sleep_until(deadline.into()).await;
                        continue;
                    }
                    Err(AdcReadError::Io(error)) => return Err(error),
                };
                return Ok(match Self::ID {
                    TohId::R6k2 | TohId::R10k | TohId::R15k => value.identify() == Self::ID,
                    TohId::Unknown => value.is_toh_present(),
                    TohId::NotPresent => unreachable!(),
                });
            }
        }
    }
}

impl BackCover<state::Attached> {
    /// Power up the connector and return [`BackCover`] in a new state in which the chip can be
    /// read.
    ///
    /// Returns an error if TOH is not present or cannot be identified.
    pub async fn power_up(mut self) -> Result<Variant, IdentificationError> {
        // TODO: Could we have some guard type for power?
        self.pwr.request_state(power::State::Bus)?;
        let adc = self.read_adc().await?;
        if self.read_int_state()? != IntState::Low {
            // INT got disconnected => TOH is no longer present.
            self.pwr.request_state(power::State::Off)?;
            return Err(IdentificationError::Disconnected);
        }

        let BackCover {
            id,
            int,
            mut pwr,
            bus,
            channel,
            ..
        } = self;
        // TODO: Is there a better way to represent this so we don't need to spell out these all?
        match adc.identify() {
            TohId::R6k2 => Ok(Variant::WithoutMemoryChip(BackCover {
                id,
                int,
                pwr,
                bus,
                channel,
                _state: PhantomData::<state::PresentNoMemoryChip>,
            })),
            TohId::R10k => Ok(Variant::With256BBlocks(BackCover {
                id,
                int,
                pwr,
                bus,
                channel,
                _state: PhantomData::<state::Present256BBlocks>,
            })),
            TohId::R15k => Ok(Variant::With64kBBlocks(BackCover {
                id,
                int,
                pwr,
                bus,
                channel,
                _state: PhantomData::<state::Present64kBBlocks>,
            })),
            TohId::NotPresent => {
                // INT pin claims that there is a cover but no resistor was found.
                pwr.request_state(power::State::Off)?;
                Err(IdentificationError::IdResistorNotDetected)
            }
            TohId::Unknown => {
                // Unsupported type.
                pwr.request_state(power::State::Off)?;
                Ok(Variant::Attached(BackCover {
                    id,
                    int,
                    pwr,
                    bus,
                    channel,
                    _state: PhantomData::<state::Attached>,
                }))
            }
        }
    }
}

impl<P: state::State + std::marker::Send> BackCover<P> {
    /// Read int state.
    pub fn read_int_state(&mut self) -> io::Result<IntState> {
        self.int.state()
    }

    /// Read ADC.
    ///
    /// Reads the Id pin multiple times and returns the median value.
    ///
    /// If the ADC does not give consistent values, this returns an error.
    pub async fn read_adc(&mut self) -> Result<AdcValue, AdcReadError> {
        self.id.read_with_tolerance(ACCEPTED_ADC_DIFFERENCE).await
    }
}

/// Trait for [`power_down`](Self::power_down) method.
pub trait PowerDown {
    /// Power down TOH.
    fn power_down(self) -> io::Result<BackCover<state::Attached>>;

    // NB: Just to workaround some inconveniences in Rust.
    /// Power down TOH.
    fn power_down_boxed(self: Box<Self>) -> io::Result<BackCover<state::Attached>>;
}

impl<S: state::State + std::marker::Send + state::Powered> PowerDown for BackCover<S> {
    fn power_down(self) -> io::Result<BackCover<state::Attached>> {
        let BackCover {
            id,
            int,
            mut pwr,
            bus,
            channel,
            ..
        } = self;
        pwr.request_state(power::State::Off)?;
        Ok(BackCover {
            id,
            int,
            pwr,
            bus,
            channel,
            _state: PhantomData,
        })
    }

    fn power_down_boxed(self: Box<Self>) -> io::Result<BackCover<state::Attached>> {
        self.power_down()
    }
}

/// Trait for [`disable_bus_power`](Self::disable_bus_power) method.
pub trait DisableBusPower {
    /// Disable bus power but leave power output enabled.
    fn disable_bus_power(self) -> io::Result<BackCover<state::Identified>>;

    // NB: Just to workaround some inconveniences in Rust.
    /// Disable bus power but leave power output enabled.
    fn disable_bus_power_boxed(self: Box<Self>) -> io::Result<BackCover<state::Identified>>;
}

impl<S: state::State + std::marker::Send + state::Identifiable> DisableBusPower for BackCover<S> {
    fn disable_bus_power(self) -> io::Result<BackCover<state::Identified>> {
        let BackCover {
            id,
            int,
            mut pwr,
            bus,
            channel,
            ..
        } = self;
        pwr.request_state(power::State::Out)?;
        Ok(BackCover {
            id,
            int,
            pwr,
            bus,
            channel,
            _state: PhantomData,
        })
    }

    fn disable_bus_power_boxed(self: Box<Self>) -> io::Result<BackCover<state::Identified>> {
        self.disable_bus_power()
    }
}

/// Trait for [`wait_disconnect`](Self::wait_disconnect) method.
#[allow(clippy::double_must_use)]
#[async_trait]
pub trait WaitDisconnect {
    /// Wait for disconnection of TOH.
    ///
    /// Returns immediately if TOH is already disconnected.
    async fn wait_disconnect(mut self) -> io::Result<BackCover<state::Detached>>;

    // NB: Just to workaround some inconveniences in Rust.
    /// Wait for disconnection of TOH for boxed instance.
    ///
    /// See also [`wait_disconnect`](Self::wait_disconnect).
    async fn wait_disconnect_boxed(mut self: Box<Self>) -> io::Result<BackCover<state::Detached>>;
}

#[async_trait]
impl<S: state::State + std::marker::Send> WaitDisconnect for BackCover<S>
where
    BackCover<S>: id::IdResistor,
{
    async fn wait_disconnect(mut self) -> io::Result<BackCover<state::Detached>> {
        let BackCover {
            mut id,
            mut int,
            pwr,
            mut bus,
            channel,
            ..
        } = self;
        'disconnect: loop {
            int.watch(IntState::High).await?;

            // Tell any receivers that we got an interrupt.
            let _ = channel.send(Interrupt);

            // Check that if the cover was actually removed by reading ADC a few more times.
            // If INT becomes low again during that time, then it must have been TOH interrupt and
            // we can continue since INT will stay high if there is no TOH. The checks try to make
            // sure we are not detecting disconnect if user the cover happens to flex a little bit.
            // This select is biased so that we prefer the low INT pin state over detecting
            // disconnect as that should be a sure way to tell that the cover is still there.
            let mut second = false;
            while select! {
                biased;

                result = int.watch(IntState::Low) => {
                    result?;
                    // INT is low again => interrupt was cleared and TOH is still present.
                    false
                }

                present = Self::check_id_pin_for_expected_resistor(&mut id) => {
                    if present? {
                        // ID pin is still connected so this was an interrupt and we should keep
                        // waiting until interrupt is cleared or TOH is removed.
                        second = false;
                    } else {
                        if !second {
                            second = true;
                        } else {
                            // TOH is disconnected.
                            break 'disconnect;
                        }
                    }
                    true
                }
            } {
                // Just to ensure we are not reading the ADC too often and we still catch INT low.
                let int_future = pin!(int.watch(IntState::Low));
                let tick_future = pin!(sleep(ADC_INTERVAL));
                future::select(int_future, tick_future).await;
            }
        }
        bus.revoke()?;
        bus.i2c_bus()?.remove_all_targets()?;
        Ok(BackCover {
            id,
            int,
            pwr,
            bus,
            channel,
            _state: PhantomData,
        })
    }

    async fn wait_disconnect_boxed(mut self: Box<Self>) -> io::Result<BackCover<state::Detached>> {
        self.wait_disconnect().await
    }
}

#[async_trait]
impl<P: state::State + std::marker::Send> IsPowered for BackCover<P> {
    type Error = io::Error;

    async fn is_powered(&mut self) -> Result<bool, Self::Error> {
        self.pwr.is_powered()
    }
}

#[async_trait]
impl<S: state::State + std::marker::Send> IsPresent for BackCover<S>
where
    BackCover<S>: id::IdResistor,
{
    type Error = io::Error;

    async fn is_present(&mut self) -> Result<bool, Self::Error> {
        use id::IdResistor;
        if matches!(Self::ID, TohId::NotPresent | TohId::Unknown) {
            // BackCover does not have a known resistor value => only way to know if it is present
            // is INT state.
            Ok(self.read_int_state()? == IntState::Low)
        } else {
            // Otherwise check ID resistor.
            self.is_expected_id_resistor_present()
        }
    }
}

/// Trait for [`read_chip`](Self::read_chip) method.
#[async_trait]
pub trait ReadChip: id::IdResistor {
    /// Use I²C to read the chip header and payload content into a vector.
    fn read_chip(&mut self) -> io::Result<Vec<u8>>;
}

#[async_trait]
impl ReadChip for BackCover<state::Present256BBlocks> {
    fn read_chip(&mut self) -> io::Result<Vec<u8>> {
        let mut result = Vec::new();
        let mut buf = [0; 256];
        for address in 0x50..0x60 {
            // Since I3C wrapper driver for I²C cannot be used without configuring devices first, we
            // are creating the devices on the bus before using them.
            let mut bus = self.bus.i2c_bus()?;
            let mut i2c = bus.i2c_dev()?;
            let target = bus.add_target(address, None)?;
            // Set target address, this won't actually do anything on the bus.
            i2c.set_target_address(address.into())?;
            // Set data address to zero which can fail if there is no such chip.
            match i2c.write_all(&[0]) {
                Ok(_) => {
                    i2c.read_exact(&mut buf)?;
                    result.extend(buf);
                    target.remove()?;
                }
                Err(error)
                    if (error.kind() == io::ErrorKind::NotFound
                        || error.raw_os_error() == Some(libc::ENXIO))
                        && address != 0x50 =>
                {
                    // No more blocks, all read.
                    target.remove()?;
                    return Ok(result);
                }
                Err(error) => {
                    // Something else went wrong.
                    let _ = target.remove();
                    return Err(error);
                }
            }
        }
        Ok(result)
    }
}

#[async_trait]
impl ReadChip for BackCover<state::Present64kBBlocks> {
    fn read_chip(&mut self) -> io::Result<Vec<u8>> {
        // The same drill as with 256B blocks chips.
        let mut bus = self.bus.i2c_bus()?;
        let target = bus.add_target(0x50, None)?;
        // This supports only one block since that is already huge for detection purposes
        // and the header size does not allow more than that anyway.
        let mut i2c = bus.i2c_dev()?;
        i2c.set_target_address(0x50)?;
        match i2c.write_all(&[0, 0]) {
            Ok(_) => {
                let mut result = Vec::with_capacity(2_usize.pow(16));
                // Read all the blocks in 4k chunks. Note that if the chip is smaller than 64k, this
                // will read repeated data but that only means we are spending some extra time. In
                // any case it is impossible to detect that since the chip will keep looping over.
                let mut buf = [0; 4096];
                for _ in 0..16 {
                    i2c.read_exact(&mut buf)?;
                    result.extend(buf);
                }
                target.remove()?;
                Ok(result)
            }
            Err(error) => {
                let _ = target.remove();
                Err(error)
            }
        }
    }
}

/// Error during TOH detection.
#[derive(Debug, Error)]
pub enum DetectionError {
    /// IO error happened.
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
    /// Parsing error happened.
    #[error("Parsing error: {0}")]
    Parse(#[from] ParseError),
    /// Powering bus up or down failed.
    #[error("Error while setting bus power: {0}")]
    BusPower(#[from] PowerStateRequestError),
}

#[async_trait]
impl<S: state::State + std::marker::Send> Detect for BackCover<S>
where
    BackCover<S>: ReadChip,
{
    type Error = DetectionError;

    async fn detect(&mut self) -> Result<Option<Info>, Self::Error> {
        // Check ID pin and INT pin one more time to see that TOH is still there and readable.
        if self.is_expected_id_resistor_present()? && self.read_int_state()? == IntState::Low {
            let content = self.read_chip()?;
            Ok(Some(Info::parse_from_bytes(&content)?))
        } else {
            Ok(None)
        }
    }
}

#[async_trait]
impl Detect for BackCover<state::PresentNoMemoryChip> {
    type Error = DetectionError;

    async fn detect(&mut self) -> Result<Option<Info>, Self::Error> {
        // Check ID pin and INT pin one more time to see that TOH is still there and readable.
        if self.is_expected_id_resistor_present()? && self.read_int_state()? == IntState::Low {
            Ok(Some(Info {
                vendor_id: 0,
                product_id: 0,
                leave_power_on: Some(true),
                ..Default::default()
            }))
        } else {
            Ok(None)
        }
    }
}

/// Trait for [`enable_target_devices`](Self::enable_target_devices) method.
pub trait EnableTargetDevices {
    /// Enable target devices from config.
    ///
    /// Consumes the [`Devices`] instance.
    fn enable_target_devices(&mut self, targets: Devices) -> io::Result<()>;
}

impl<S: state::State + std::marker::Send + state::Identifiable> EnableTargetDevices
    for BackCover<S>
{
    fn enable_target_devices(&mut self, targets: Devices) -> io::Result<()> {
        let mut bus = self.bus.i2c_bus()?;
        for config::parse::Device {
            address,
            name,
            driver: _,
        } in targets.0.into_iter()
        {
            bus.add_target(address, name.as_deref())?;
        }
        // TODO: Bind drivers
        Ok(())
    }
}

/// Receiver for interrupts.
///
/// Implements [`WaitInterrupt`].
#[derive(Debug)]
pub struct InterruptReceiver {
    receiver: watch::Receiver<Interrupt>,
}

#[async_trait]
impl<S: state::State + std::marker::Send + state::Identifiable> SubscribeInterrupts
    for BackCover<S>
{
    type Receiver = InterruptReceiver;
    type Error = Infallible;

    async fn subscribe_interrupts(&mut self) -> Result<Self::Receiver, Self::Error> {
        Ok(InterruptReceiver {
            receiver: self.channel.subscribe(),
        })
    }
}

#[async_trait]
impl WaitInterrupt for InterruptReceiver {
    type Error = watch::error::RecvError;

    async fn wait_interrupt(&mut self) -> Result<Interrupt, Self::Error> {
        self.receiver.changed().await.map(|_| Interrupt)
    }
}
