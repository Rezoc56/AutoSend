//! AutoSend — sends prepared text by a global hotkey.
//!
//! Rust rewrite of AutoSend.py with a small layered architecture:
//! * `core`     — pure logic (engine, settings, version, cancel token), unit-tested;
//! * `platform` — Win32 only (low-level keyboard hook, hotkey model, SendInput typing);
//! * `events`   — channel messages between threads (no shared UI state);
//! * `worker` / `update` — background threads (sender, update checker);
//! * `app` / `theme` — egui UI; the main thread only draws and reacts to events.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod core;
mod events;
mod platform;
mod theme;
mod update;
mod worker;

use std::sync::Arc;

/// Application version (from Cargo.toml). Compared against `version.txt` on GitHub.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

const WINDOW_TITLE: &str = "AutoSend";
const WINDOW_SIZE: [f32; 2] = [480.0, 502.0];

fn main() -> eframe::Result {
    let loaded = core::settings::load();

    let viewport = eframe::egui::ViewportBuilder::default()
        .with_title(WINDOW_TITLE)
        .with_inner_size(WINDOW_SIZE)
        .with_resizable(false)
        .with_maximize_button(false)
        .with_icon(Arc::new(theme::make_icon()))
        .with_window_level(if loaded.settings.topmost {
            eframe::egui::WindowLevel::AlwaysOnTop
        } else {
            eframe::egui::WindowLevel::Normal
        });

    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(app::AutoSendApp::new(cc, loaded)))),
    )
}
