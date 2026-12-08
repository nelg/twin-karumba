#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")] // no console window on Windows
//! Twin Karumba: Rust + macroquad prototype of level 1.
//!
//! Layout of the code:
//! - `level.rs`   reads levels/level1.txt (the shared ASCII format)
//! - `tuning.rs`  reads tuning.json into a typed `Cfg`
//! - `terrain.rs` bakes the land into pixel-art textures and draws the parallax sky
//! - `game.rs`    players, enemies, weapons, pickups, boss, level flow
//! - `fx.rs`      explosions and particles, `hud.rs` the HUD bar
//! - `pixel.rs`   placeholder sprites painted in code + the 5x5 HUD font
//! - `assets.rs`  file loading, sprite sheets, sound effects
//!
//! Everything is drawn in art pixels (960x540) into a 1920x1080 render target, so
//! each art pixel is a 2x2 block, then scaled to the window (optionally through a
//! CRT shader).

include!("app.rs");
