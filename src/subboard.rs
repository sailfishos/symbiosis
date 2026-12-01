// SPDX-FileCopyrightText: 2026 Jolla Mobile Ltd
//
// SPDX-License-Identifier: BSD-3-Clause

//! Sub board handling.

const SUB_BOARD_TYPE_PATH: &str = "/sys/class/yft_sub_board/type";

use crate::attr;
use std::io::Result;

/// Sub board info.
pub struct SubBoard {}

impl SubBoard {
    /// Check if the sub board is I3C compatible.
    ///
    /// This only checks if the sub board is such version that the buffer chip has been designed for
    /// use with I3C.
    pub fn i3c_compatible() -> Result<bool> {
        Ok(attr::read_attribute_to_string(SUB_BOARD_TYPE_PATH)? == "i3c\n")
    }
}
