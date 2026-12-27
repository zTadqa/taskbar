//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod agents;
pub mod button;
pub mod calc;
pub mod codes;
pub mod config;
pub mod date;
pub mod desktops;
pub mod discord;
pub mod edit;
pub mod feeds;
pub mod fold;
pub mod i18n;
pub mod ics;
pub mod layout;
pub mod memory;
pub mod quickadd;
pub mod release;
pub mod removal;
pub mod search;
pub mod stash;
pub mod store;
pub mod tasks;
pub mod tidy;
pub mod tiles;
pub mod toast;
pub mod tray_menu;
pub mod usage;
pub mod wave;

pub use smooth_shapes::{color, geom, rect, Rect};

/// The one place the product name lives.
pub const APP: &str = "Smooth";
