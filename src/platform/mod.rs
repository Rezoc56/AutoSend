//! Platform layer: everything that touches Win32 lives behind this module.
//! The rest of the app (UI, engine, settings) never calls the Windows API directly.

pub mod hook;
pub mod hotkey;
pub mod input;
