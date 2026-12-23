// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! I3C temperature sensor example.
//!
//! This is an example of using I3C transfers with a temperature sensor chip. The chip can be
//! used via I²C as well and this implements both.

mod config;
mod sensor;

use crate::sensor::Sensor;
use argh::FromArgs;
use std::time::Duration;
use symbiosis::toh::*;
use tokio::time::sleep;

const PID_TEMPLATE: u64 = 0x0236152A0000;

#[derive(FromArgs)]
#[argh(description = "Control I3C temperature sensor")]
struct Arguments {
    #[argh(subcommand)]
    command: Command,
    /// verbose output.
    #[argh(switch, short = 'v', long = "verbose")]
    verbose: bool,
}

#[derive(FromArgs)]
#[argh(subcommand)]
enum Command {
    ReadTemperature(ReadTemperature),
    LogTemperature(LogTemperature),
}

#[derive(FromArgs)]
#[argh(subcommand, name = "read", description = "Read temperature once")]
struct ReadTemperature {}

#[derive(FromArgs)]
#[argh(subcommand, name = "log", description = "Log temperature")]
struct LogTemperature {}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Arguments = argh::from_env();

    let mut toh = Toh::new().await?;
    match (&toh).detect().await {
        Ok(Some(info)) => {
            if let Some(ExtraValue::Text(chip)) = info.extra.get("temp-sensor-chip") {
                if chip == "p3t17550p" {
                    if args.verbose {
                        println!(
                            "Found TOH {:04x}:{:04x} with p3t17550p sensor",
                            info.vendor_id, info.product_id
                        );
                    }
                } else {
                    return Err("Unknown sensor: {chip}".into());
                }

                // This is matched to the address or provisional ID.
                let Some(required) = ({
                    if let Some(ExtraValue::U64(address)) = info.extra.get("temp-sensor-address") {
                        u8::try_from(*address).ok()
                    } else {
                        None
                    }
                }) else {
                    return Err("Sensor address has not been configured".into());
                };

                // Get the devices of the TOH and see if any of those match.
                let mut target_to_use = None;
                let targets = toh.list_targets().await?;
                for target in targets {
                    if args.verbose {
                        println!("{target}");
                    }
                    if let Some(device) = target.i3c_device().await? {
                        match device.provisional_id().await {
                            Ok(pid) => {
                                if pid == PID_TEMPLATE | u64::from(required) {
                                    match device.dynamic_address().await {
                                        Ok(dynamic_address) => {
                                            if args.verbose {
                                                println!("Found I3C sensor with dynamic address: {dynamic_address:04x}");
                                            }
                                            target_to_use = Some((true, dynamic_address));
                                            break;
                                        }
                                        Err(error) => {
                                            println!(
                                                "Failed to dynamic address for {pid:012x}: {error}"
                                            );
                                        }
                                    }
                                }
                            }
                            Err(error) => {
                                println!("Failed to fetch address for I3C device: {error}");
                            }
                        }
                    } else if let Some(device) = target.i2c_device().await? {
                        match device.address().await {
                            Ok(address) => {
                                if address == required {
                                    if args.verbose {
                                        println!("Found I²C sensor with address: {address:04x}");
                                    }
                                    target_to_use = Some((false, address));
                                    break;
                                }
                            }
                            Err(error) => {
                                println!("Failed to fetch address for I²C device: {error}");
                            }
                        }
                    }
                }
                let (use_i3c, address) = if let Some(tuple) = target_to_use {
                    tuple
                } else {
                    return Err("Sensor target has not been configured".into());
                };

                toh.access_i2c_dev(move |dev| {
                    Box::pin(async move {
                        let mut sensor = Sensor::new(dev, address)?;
                        if use_i3c {
                            if args.verbose {
                                println!("Enabling I3C transfers");
                            }
                            sensor.use_i3c_transfers()?;
                        }
                        match args.command {
                            Command::ReadTemperature(_) => {
                                let result = sensor.read_temperature()?;
                                println!("{result:.04} °C");
                            }
                            Command::LogTemperature(_) => loop {
                                let result = sensor.read_temperature()?;
                                sleep(Duration::from_secs(1)).await;
                                println!("{result:.04} °C");
                            },
                        }
                        Ok::<(), std::io::Error>(())
                    })
                })
                .await??;

                Ok(())
            } else {
                Err("This is not the TOH we are looking for".into())
            }
        }
        Ok(None) => Err("TOH is not present or is of unsupported type".into()),
        Err(FetchingInfoError::Common(error)) => Err(error.to_string().into()),
        Err(FetchingInfoError::Conversion(error)) => {
            // Would not expect this kind of errors but who knows
            Err(format!("Conversion error: {error}").into())
        }
    }
}
