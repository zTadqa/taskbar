//! Where pictures come from. A key is an app id, a path, or one of these prefixes.
use smooth_platform::image::Pixels;
use smooth_platform::{apps, image};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

/// Pixels of an app icon; depends on how fine the screens are.
pub static SIZE: AtomicI32 = AtomicI32::new(64);

/// Pictures that came with notifications.
pub const FACE: &str = "face:";
/// The picture of the account.
pub const ME: &str = "me:";

/// Pictures to look at closely: only a few of them are kept.
pub const BIG: &str = "big:";
/// The longer side of a picture that is looked at closely.
pub const LONG_SIDE: u32 = 720;

/// Slow; runs on a worker thread.
pub fn load(key: &str) -> Option<Pixels> {
    load_at(key, SIZE.load(Relaxed))
}

pub fn load_at(key: &str, size: i32) -> Option<Pixels> {
    if let Some(id) = key.strip_prefix("preview:app:") {
        return app(id, size * 2);
    }
    if let Some(p) = key.strip_prefix("preview:") {
        return apps::preview(p, 256);
    }
    if let Some(p) = key.strip_prefix(BIG) {
        return image::load(p, LONG_SIDE).ok().or_else(|| apps::preview(p, 256));
    }
    if let Some(p) = key.strip_prefix("wall:") {
        return image::load(p, 280).ok();
    }
    if let Some(p) = key.strip_prefix(FACE).or_else(|| key.strip_prefix(ME)) {
        return image::load(p, 128).ok();
    }
    match key {
        "logo:Claude" => return image::decode(include_bytes!("logo-claude.png"), 0).ok(),
        "logo:Codex" => return image::decode(include_bytes!("logo-codex.png"), 0).ok(),
        _ => {}
    }
    if key.starts_with("tray:") || key.is_empty() {
        return None;
    }
    app(key, size)
}

fn app(key: &str, size: i32) -> Option<Pixels> {
    let ext = std::path::Path::new(key).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // An icon chosen by the user.
    if key.contains(":\\") && ["png", "jpg", "jpeg", "ico", "webp", "bmp"].contains(&ext.as_str()) {
        return image::load(key, size.max(96) as u32).ok();
    }
    apps::icon(key, size).or_else(|| apps::sender_icon(key)).or_else(|| {
        // The same logos used for the memory samples, when there is no installed app.
        let i = ["Claude", "MSEdge", "Codex"].iter().position(|id| *id == key)?;
        let sheet = image::decode(include_bytes!("memory-icons.png"), 0).ok()?;
        Some(Pixels { w: 24, h: 24, bgra: sheet.bgra.as_chunks::<{ 24 * 24 * 4 }>().0.get(i)?.to_vec() })
    })
}

#[test]
fn the_search_card_can_use_more_pixels_than_the_grid() {
    use windows::Win32::System::Com::*;
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
    let id = r"C:\Windows\System32\Taskmgr.exe";
    let (tile, card) = (load(id).unwrap(), load(&format!("preview:app:{id}")).unwrap());
    unsafe { CoUninitialize() };
    assert!(tile.w < 73 && card.w >= 73);
}
