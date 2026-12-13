#![no_std]
#![forbid(unsafe_code)]

//! Watch power policy. Feed validated readings to [`Monitor`] and use
//! [`Display::choose`] to pace drawing and dim or blank the panel.
//! The separate [`estimates`] model is for host-side budget comparisons.

mod display;
pub mod estimates;
pub mod recovery;

pub use display::{Display, Monitor, Supply};
// Keep existing host callers source compatible.
pub use estimates::*;
