//! The colours of the Smooth taskbar, taken from a screenshot of it.
use gpui::{Hsla, Rgba, rgb, rgba};

pub const BACK: u32 = 0x000000;
pub const PANEL: u32 = 0x0d0a0a;
pub const RAISED: u32 = 0x131111;
pub const EDGE: u32 = 0x2a2727;
pub const HOVER: u32 = 0x1d1b1b;
pub const CHOSEN: u32 = 0x262323;
pub const TILE: u32 = 0x171515;
pub const TEXT: u32 = 0xf6f6f8;
pub const SOFT: u32 = 0xd6d2d2;
pub const GREY: u32 = 0xa39e9e;
pub const FAINT: u32 = 0x6b6767;
pub const RED: u32 = 0xef5461;

pub fn c(hex: u32) -> Rgba {
    rgb(hex)
}
pub fn shade() -> Hsla {
    rgba(0x000000b8).into()
}
