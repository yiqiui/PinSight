//! Small shared helpers.

use std::path::{Path, PathBuf};

use image::{RgbImage, RgbaImage};
use serde::{Deserialize, Serialize};

/// Timestamp used in generated file names.
#[allow(dead_code)] // kept for ad-hoc tooling; the naming engine has its own
pub fn timestamp() -> String {
    chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string()
}

/// Default file stem for a capture, e.g. `PinSight_2026-10-22_16-07-04`.
#[allow(dead_code)]
pub fn capture_stem() -> String {
    format!("PinSight_{}", timestamp())
}

/// What a saved capture should be called and how it should be encoded.
#[derive(Debug, Clone)]
pub struct SaveOptions {
    /// The file-name template, see `crate::naming`.
    pub template: String,
    /// Encoder quality, 1–100. Ignored by PNG.
    pub quality: u8,
    /// If set (and the format is JPEG), lower quality until the file fits in
    /// this many KiB. Lossless formats cannot honour a size target.
    pub max_kb: Option<usize>,
    /// Image format of the written file.
    pub format: ImageFormat,
    /// Title of the active window, available to the template as `%title%`.
    pub title: String,
    /// Border / shadow / watermark applied before encoding.
    pub decorations: crate::decorate::Decorations,
}

/// The formats a capture can be written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    #[default]
    Png,
    Jpeg,
    Webp,
    /// Uncompressed 24/32-bit; huge files, universal compatibility.
    Bmp,
    /// Tagged image file, lossless; common in print and document pipelines.
    Tiff,
    /// Animated GIF still stores a single frame fine; useful for dropping a
    /// capture into a chat that only accepts GIF.
    Gif,
}

/// File extensions offered for a save, in the order the naming dialog lists
/// them.
#[allow(dead_code)]
pub const FORMATS: &[(ImageFormat, &str)] = &[
    (ImageFormat::Png, "png"),
    (ImageFormat::Jpeg, "jpg"),
    (ImageFormat::Jpeg, "jpeg"),
    (ImageFormat::Webp, "webp"),
    (ImageFormat::Bmp, "bmp"),
    (ImageFormat::Tiff, "tiff"),
    (ImageFormat::Gif, "gif"),
];

impl ImageFormat {
    /// The extension used for the written file, without a dot.
    pub fn extension(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::Jpeg => "jpg",
            ImageFormat::Webp => "webp",
            ImageFormat::Bmp => "bmp",
            ImageFormat::Tiff => "tiff",
            ImageFormat::Gif => "gif",
        }
    }
}

impl Default for SaveOptions {
    fn default() -> Self {
        Self {
            template: crate::naming::DEFAULT_TEMPLATE.to_string(),
            quality: 90,
            max_kb: None,
            format: ImageFormat::Png,
            title: String::new(),
            decorations: crate::decorate::Decorations::default(),
        }
    }
}

/// Write a capture to `dir`, naming the file from the template.
///
/// The stem is expanded and sanitised, so a window title with a colon in it
/// still yields a writable path. When the target exists, a counter is added
/// rather than overwriting the earlier shot.
pub fn save_image(image: &RgbaImage, dir: &Path, options: &SaveOptions) -> anyhow::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    // Apply border / shadow / watermark before any format-specific encoding.
    // Skip the clone entirely when nothing is requested, so the common path is
    // byte-for-byte what it was before decorations existed.
    let decorated = (!options.decorations.is_empty())
        .then(|| crate::decorate::decorate_image(image, &options.decorations));
    let image = decorated.as_ref().unwrap_or(image);
    let stem = crate::naming::sanitize(&crate::naming::expand(&options.template, &options.title));
    let path = unique_path(dir, &stem, options.format.extension());
    match options.format {
        ImageFormat::Png => image.save(&path)?,
        ImageFormat::Jpeg => {
            // JPEG has no alpha channel. Transparent pixels are composited
            // over white so they do not turn black.
            let mut rgb = RgbImage::new(image.width(), image.height());
            for (out, src) in rgb.pixels_mut().zip(image.pixels()) {
                let alpha = src.0[3] as u32;
                let blend =
                    |c: u8| -> u8 { ((c as u32 * alpha + 255 * (255 - alpha)) / 255) as u8 };
                out.0 = [blend(src.0[0]), blend(src.0[1]), blend(src.0[2])];
            }
            // Encode into memory so a size target can retry at lower quality
            // and, if needed, a smaller size. Writing straight to the file
            // would leave a half-written image when a retry was needed.
            let target_bytes = options.max_kb.map(|kb| kb.saturating_mul(1024));
            let mut quality = options.quality.clamp(1, 100);
            let mut current = rgb;
            let bytes = loop {
                let mut cursor = std::io::Cursor::new(Vec::new());
                {
                    let mut jpeg =
                        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut cursor, quality);
                    jpeg.encode(
                        current.as_raw(),
                        current.width(),
                        current.height(),
                        image::ExtendedColorType::Rgb8,
                    )?;
                }
                let encoded = cursor.into_inner();
                let Some(limit) = target_bytes else {
                    break encoded;
                };
                if encoded.len() <= limit {
                    break encoded;
                }
                // First lower quality; once at the floor, shrink the image.
                // Pure noise cannot reach a tiny byte budget at quality 10
                // alone, so without the resize step the cap would silently
                // fail for exactly the images that need it most.
                if quality > 10 {
                    quality = quality.saturating_sub(8).max(10);
                    continue;
                }
                if current.width() <= 16 || current.height() <= 16 {
                    break encoded; // as small as we can make it
                }
                let nw = ((current.width() as f32 * 0.85).round() as u32).max(16);
                let nh = ((current.height() as f32 * 0.85).round() as u32).max(16);
                current = image::imageops::resize(
                    &current,
                    nw,
                    nh,
                    image::imageops::FilterType::Triangle,
                );
            };
            std::fs::write(&path, &bytes)?;
        }
        ImageFormat::Webp => {
            image::DynamicImage::ImageRgba8(image.clone())
                .save_with_format(&path, image::ImageFormat::WebP)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        }
        // The remaining encoders all go through the image crate's format
        // registry, which handles the pixel conversion itself.
        ImageFormat::Bmp | ImageFormat::Tiff | ImageFormat::Gif => {
            let codec = match options.format {
                ImageFormat::Bmp => image::ImageFormat::Bmp,
                ImageFormat::Tiff => image::ImageFormat::Tiff,
                _ => image::ImageFormat::Gif,
            };
            image::DynamicImage::ImageRgba8(image.clone())
                .save_with_format(&path, codec)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        }
    }
    Ok(path)
}

/// Find a free path, appending `_1`, `_2`, … when the name is taken.
fn unique_path(dir: &Path, stem: &str, extension: &str) -> PathBuf {
    let mut candidate = dir.join(format!("{stem}.{extension}"));
    let mut counter = 1;
    while candidate.exists() {
        candidate = dir.join(format!("{stem}_{counter}.{extension}"));
        counter += 1;
    }
    candidate
}

/// Write a PNG to the given directory and return the full path.
#[allow(dead_code)]
pub fn save_png(image: &RgbaImage, dir: &Path, stem: &str) -> anyhow::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{stem}.png"));
    image.save(&path)?;
    Ok(path)
}

/// Hand the idle working set back to the OS.
///
/// A tray tool sits idle for hours; keeping ~90 MB of GL driver pages and
/// mapped font data resident the whole time is pure waste. Trimming is cheap
/// and the pages fault back in on the next interaction (a few ms), which is a
/// good trade for an app that is idle 99 % of the time.
#[cfg(windows)]
pub fn trim_working_set() {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    unsafe {
        // usize::MAX for both bounds tells the OS to trim as much as it can.
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

#[cfg(not(windows))]
pub fn trim_working_set() {}

/// Short notification sound when a capture is copied or saved.
///
/// Plays a user-selected sound file when one is configured and exists;
/// otherwise falls back to the default system beep. A no-op off Windows.
pub fn play_notification(sound_file: Option<&Path>) {
    // Off Windows this is a no-op, so the argument is deliberately unused
    // there (`clippy -D warnings` on the Linux CI would flag it otherwise).
    #[cfg(not(windows))]
    let _ = sound_file;
    #[cfg(windows)]
    {
        if let Some(path) = sound_file {
            if path.exists() {
                use std::os::windows::ffi::OsStrExt;
                use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME};
                let wide: Vec<u16> = path
                    .as_os_str()
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                unsafe {
                    let _ = PlaySoundW(
                        windows::core::PCWSTR(wide.as_ptr()),
                        None,
                        SND_FILENAME | SND_ASYNC,
                    );
                }
                return;
            }
        }
        use windows::Win32::System::Diagnostics::Debug::MessageBeep;
        use windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK;
        unsafe {
            let _ = MessageBeep(MB_ICONASTERISK);
        }
    }
}

/// Save to an explicit path (used by "Save as…" in the pin context menu).
pub fn save_png_to(image: &RgbaImage, path: &Path) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    image.save(path)?;
    Ok(())
}

/// Convert an RGBA image into the byte layout `arboard` expects.
pub fn to_arboard(image: &RgbaImage) -> arboard::ImageData<'static> {
    arboard::ImageData {
        width: image.width() as usize,
        height: image.height() as usize,
        bytes: std::borrow::Cow::Owned(image.as_raw().clone()),
    }
}

pub fn open_path(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("explorer").arg(path).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

/// Open a URL in the default browser.
///
/// This bypasses `egui::Context::open_url`: eframe is built with
/// `default-features = false` here, so egui-winit's `webbrowser` feature is off
/// and `open_url` is a silent no-op (it only logs). Shelling out to the OS
/// opener always works.
pub fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // `start` treats the first quoted arg as the window title, so pass an
        // empty title before the URL.
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

/// A rough "is this a virtual/remote monitor" check is unnecessary; we simply
/// pick the monitor whose rectangle contains the point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl PhysRect {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w as i32 && y < self.y + self.h as i32
    }
}

/// `mm:ss` for a duration given in seconds. Shared by the recording pill and
/// the settings sliders so both render a limit the same way.
pub fn fmt_seconds(seconds: u32) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_every_supported_format() {
        let dir = std::env::temp_dir().join(format!("pinsight-save-{}", std::process::id()));
        let image = RgbaImage::from_pixel(8, 8, image::Rgba([200, 30, 40, 255]));
        for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Webp] {
            let options = SaveOptions {
                template: "T_$yyyy-MM-dd$".into(),
                quality: 90,
                max_kb: None,
                format,
                title: String::new(),
                decorations: crate::decorate::Decorations::default(),
            };
            let path = save_image(&image, &dir, &options).expect("save");
            assert!(path.exists(), "missing file for {format:?}");
            assert_eq!(
                path.extension().and_then(|e| e.to_str()),
                Some(format.extension()),
                "wrong extension for {format:?}"
            );
            assert!(
                !path.to_string_lossy().contains('$'),
                "template left unexpanded"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn jpeg_max_kb_lowers_quality_to_fit() {
        // A noisy image compresses poorly, so a 2 KiB target forces retries.
        let mut seed = 0x1234_5678u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed & 0xFF) as u8
        };
        let image = RgbaImage::from_fn(160, 160, |_, _| image::Rgba([next(), next(), next(), 255]));
        let dir = std::env::temp_dir().join(format!("pinsight-maxkb-{}", std::process::id()));
        let base = SaveOptions {
            template: "cap".into(),
            quality: 95,
            max_kb: None,
            format: ImageFormat::Jpeg,
            title: String::new(),
            decorations: crate::decorate::Decorations::default(),
        };
        let full = save_image(&image, &dir, &base).unwrap();
        let full_size = std::fs::metadata(&full).unwrap().len();
        let mut capped = base.clone();
        capped.max_kb = Some(2);
        let small = save_image(&image, &dir, &capped).unwrap();
        let small_size = std::fs::metadata(&small).unwrap().len();
        assert!(full_size > 2 * 1024, "test image should exercise the cap");
        assert!(
            small_size <= 2 * 1024,
            "capped file {small_size} > 2048 bytes"
        );
        assert!(small_size < full_size, "capped file should be smaller");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
