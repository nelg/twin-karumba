//! The few things that differ between the desktop game and the browser build
//! (WebAssembly, `--target wasm32-unknown-unknown`).
//!
//! A browser has no files, environment variables or threads, so on the web:
//! - the test switches (`TK_PLAY=1` ...) come from the page address (`?play=1`),
//! - save files (the high score table) are kept in the browser's local storage,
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
        /// Writes a stored save file into `out`. Returns its length, or -1 if there is none.
        pub fn tk_store_get(name: *const u8, name_len: usize, out: *mut u8, cap: usize) -> i32;
        /// Stores a save file (UTF-8 text).
        pub fn tk_store_set(name: *const u8, name_len: usize, text: *const u8, text_len: usize);
        /// Seconds of sound queued ahead of the speakers.
        pub fn tk_audio_queued() -> f32;
        /// Queues interleaved stereo f32 samples at 44.1 kHz.
        pub fn tk_audio_push(samples: *const f32, len: usize);
        /// Sends a run to the hall of fame: address, then the recording. Gives up after `secs`.
        pub fn tk_hall_send(url: *const u8, url_len: usize, file: *const u8, file_len: usize, secs: u32);
        /// Asks the hall for what's at an address. Gives up after `secs`.
        pub fn tk_hall_get(url: *const u8, url_len: usize, secs: u32);
        /// The answer (status 0: not reached). Returns its length, or -1 while it isn't there.
        pub fn tk_hall_poll(status: *mut u32, out: *mut u8, cap: usize) -> i32;
        /// Opens a web page in a new tab.
        pub fn tk_open(url: *const u8, url_len: usize);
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
    let mut buf = [0u8; 512]; // TK_REPLAY can be a whole web address
    let n = unsafe { js::tk_option(name.as_ptr(), name.len(), buf.as_mut_ptr(), buf.len()) };
    if n < 0 {
        return None;
    }
    Some(String::from_utf8_lossy(&buf[..(n as usize).min(buf.len())]).into_owned())
}

/// Where a save file (high scores, the phone's device name) lives on disk:
/// Android uses the app's private folder, a single-file build the folder next to
/// the executable, otherwise the folder above assets/. Installed by a Linux package
/// (/usr/bin, which players can't write to) it's ~/.local/share/twin-karumba/.
#[cfg(not(target_arch = "wasm32"))]
pub fn save_path(name: &str) -> std::path::PathBuf {
    use crate::assets;
    if cfg!(target_os = "android") {
        let dir = std::path::PathBuf::from("/data/data/nz.ogilvie.twinkarumba/files");
        let _ = std::fs::create_dir_all(&dir);
        return dir.join(name);
    }
    if assets::embedded() {
        if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())) {
            if cfg!(target_os = "linux") && dir.starts_with("/usr") {
                if let Some(data) = user_data_dir() {
                    let _ = std::fs::create_dir_all(&data);
                    return data.join(name);
                }
            }
            return dir.join(name);
        }
    }
    assets::asset_dir().join("..").join(name)
}

/// The player's own data folder on Linux ($XDG_DATA_HOME, normally ~/.local/share).
#[cfg(not(target_arch = "wasm32"))]
fn user_data_dir() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    let base = xdg.or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("twin-karumba"))
}

/// Reads a small save file (None if there isn't one).
#[cfg(not(target_arch = "wasm32"))]
pub fn read_save(name: &str) -> Option<String> {
    std::fs::read_to_string(save_path(name)).ok()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn write_save(name: &str, text: &str) {
    let _ = std::fs::write(save_path(name), text);
}

/// In the browser a save file is an entry in the page's local storage.
#[cfg(target_arch = "wasm32")]
pub fn read_save(name: &str) -> Option<String> {
    let mut buf = vec![0u8; 2 << 20]; // the recording of a level can be long
    let n = unsafe { js::tk_store_get(name.as_ptr(), name.len(), buf.as_mut_ptr(), buf.len()) };
    if n < 0 {
        return None;
    }
    buf.truncate(n as usize);
    Some(String::from_utf8_lossy(&buf).into_owned())
}

#[cfg(target_arch = "wasm32")]
pub fn write_save(name: &str, text: &str) {
    unsafe { js::tk_store_set(name.as_ptr(), name.len(), text.as_ptr(), text.len()) }
}

/// Call once when loading is finished.
pub fn ready() {
    #[cfg(target_arch = "wasm32")]
    unsafe {
        js::tk_ready()
    }
}

/// A line for the terminal, or the browser's console.
pub fn log(text: &str) {
    if WEB {
        macroquad::logging::info!("{}", text);
    } else {
        eprintln!("{text}");
    }
}

/// Opens a web page (https only) in the player's browser.
#[cfg(target_arch = "wasm32")]
pub fn open_page(url: &str) {
    unsafe { js::tk_open(url.as_ptr(), url.len()) };
}

/// Opens a web page (https only) in the player's browser.
#[cfg(target_os = "android")]
pub fn open_page(url: &str) {
    use macroquad::miniquad::native::android::{ACTIVITY, attach_jni_env};
    // MainActivity.tkOpen (put there by android/build-apk.sh) hands it to the phone
    let Ok(text) = std::ffi::CString::new(url) else { return };
    unsafe {
        let env = attach_jni_env();
        let class = (**env).GetObjectClass.unwrap()(env, ACTIVITY);
        let method = (**env).GetMethodID.unwrap()(env, class, c"tkOpen".as_ptr(), c"(Ljava/lang/String;)V".as_ptr());
        if method.is_null() {
            (**env).ExceptionClear.unwrap()(env);
            return;
        }
        let page = (**env).NewStringUTF.unwrap()(env, text.as_ptr());
        (**env).CallVoidMethod.unwrap()(env, ACTIVITY, method, page);
        (**env).DeleteLocalRef.unwrap()(env, page);
        (**env).DeleteLocalRef.unwrap()(env, class);
    }
}

/// Opens a web page (https only) in the player's browser.
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub fn open_page(url: &str) {
    use std::process::{Command, Stdio};
    let mut c = if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" })
    };
    match c.arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        // wait for it on the side, so it doesn't stay behind as a zombie
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => log(&format!("can't open {url}: {e}")),
    }
}
