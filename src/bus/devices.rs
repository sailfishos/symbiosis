// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! Kernel devices iterator.

use std::fs::{read_dir, ReadDir};
use std::io::Result;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

mod address {
    /// Helper trait to generalize over `from_str_radix` of primitive integer types.
    pub trait Address {
        fn from_str(address: &str) -> Option<Self>
        where
            Self: Sized;
    }

    impl Address for u8 {
        fn from_str(address: &str) -> Option<Self> {
            u8::from_str_radix(address, 16).ok()
        }
    }

    impl Address for u64 {
        fn from_str(address: &str) -> Option<Self> {
            u64::from_str_radix(address, 16).ok()
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Device<T: address::Address> {
    pub(crate) address: T,
    pub(crate) path: PathBuf,
}

/// Iterator for kernel devices.
#[derive(Debug)]
pub(crate) struct Devices<T: address::Address> {
    dir: ReadDir,
    filter: String,
    _address_type: PhantomData<T>,
}

impl<T: address::Address> Devices<T> {
    /// Create new instance for path with given bus number.
    pub fn new<P: AsRef<Path>>(path: P, bus: u8) -> Result<Self> {
        Ok(Self {
            dir: read_dir(path)?,
            filter: format!("{}-", bus),
            _address_type: PhantomData,
        })
    }
}

impl<T: address::Address> Iterator for Devices<T> {
    type Item = Result<Device<T>>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let entry = self.dir.next()?;
            let path = match entry {
                Err(error) => return Some(Err(error)),
                Ok(entry) => {
                    if entry
                        .file_type()
                        .map(|metadata| metadata.is_dir())
                        .unwrap_or(false)
                    {
                        entry.path()
                    } else {
                        continue;
                    }
                }
            };
            if let Some(address) = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_prefix(&self.filter))
                .and_then(|address| T::from_str(address))
            {
                return Some(Ok(Device { path, address }));
            }
        }
    }
}
