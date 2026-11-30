//! The few things that differ between the desktop game and the browser build
//! (WebAssembly, `--target wasm32-unknown-unknown`).
//!
//! A browser has no files, environment variables or threads, so on the web:
//! - the test switches (`TK_PLAY=1` ...) come from the page address (`?play=1`),
//! - the high score is kept in the browser's local storage,
//! - sound goes to Web Audio (see `audio.rs`).
//!
//! The browser side of these calls is `web/twin-karumba.js`.
//!
//! Rust note: `#[cfg(target_arch = "wasm32")]` keeps an item only in the browser
//! build, and `#[cfg(not(...))]` only in the desktop builds.

/// True in the browser build.
pub const WEB: bool = cfg!(target_arch = "wasm32");

/// Functions the page provides (web/twin-karumba.js).
#[cfg(target_arch = "wasm32")]
pub mod js {
    // Rust note: the `link` line says these come from the page (the "env" imports
    // of the WebAssembly module) instead of from a library.
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        /// Writes the value of a page option into `out`. Returns its length, or -1 if it isn't set.
        pub fn tk_option(name: *const u8, name_len: usize, out: *mut u8, cap: usize) -> i32;
        /// The saved high score, or -1 if there is none.
        pub fn tk_hiscore_get() -> i32;
        pub fn tk_hiscore_set(score: i32);
        /// Seconds of sound queued ahead of the speakers.
        pub fn tk_audio_queued() -> f32;
        /// Queues interleaved stereo f32 samples at 44.1 kHz.
        pub fn tk_audio_push(samples: *const f32, len: usize);
        /// Loading is done: the page hides its "Loading" text.
        pub fn tk_ready();
    }
}

/// A test switch such as `TK_PLAY`: an environment variable on the desktop, and
/// the matching page option in the browser (`TK_START_SECTION` is `?start_section=4`).
#[cfg(not(target_arch = "wasm32"))]
pub fn option(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

#[cfg(target_arch = "wasm32")]
pub fn option(name: &str) -> Option<String> {
    let mut buf = [0u8; 64];
    let n = unsafe { js::tk_option(name.as_ptr(), name.len(), buf.as_mut_ptr(), buf.len()) };
    if n < 0 {
        return None;
    }
    Some(String::from_utf8_lossy(&buf[..(n as usize).min(buf.len())]).into_owned())
}

#[cfg(not(target_arch = "wasm32"))]
fn hiscore_path() -> std::path::PathBuf {
    use crate::assets;
    // a single-file build keeps the high score next to the executable
    if assets::embedded() {
        if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())) {
            return dir.join("hiscore.txt");
        }
    }
    assets::asset_dir().join("..").join("hiscore.txt")
}

#[cfg(not(target_arch = "wasm32"))]
pub fn load_hiscore() -> Option<i32> {
    std::fs::read_to_string(hiscore_path()).ok().and_then(|s| s.trim().parse().ok())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_hiscore(score: i32) {
    let _ = std::fs::write(hiscore_path(), score.to_string());
}

#[cfg(target_arch = "wasm32")]
pub fn load_hiscore() -> Option<i32> {
    let v = unsafe { js::tk_hiscore_get() };
    (v >= 0).then_some(v)
}

#[cfg(target_arch = "wasm32")]
pub fn save_hiscore(score: i32) {
    unsafe { js::tk_hiscore_set(score) }
}

/// Call once when loading is finished.
pub fn ready() {
    #[cfg(target_arch = "wasm32")]
    unsafe {
        js::tk_ready()
    }
}
