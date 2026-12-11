use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use half::f16;
use image::{DynamicImage, ImageEncoder, ImageFormat, ImageReader, RgbaImage};

use crate::grading::srgb_to_linear_channel;

static NEXT_FRAME_ID: AtomicU64 = AtomicU64::new(1);

fn next_frame_id() -> u64 {
    NEXT_FRAME_ID.fetch_add(1, Ordering::Relaxed)
}

/// Identifies the type of media loaded into Lumagrade.
/// Video support can plug into this enum and the `MediaSource` trait
/// without changing the GPU grading pipeline.
#[derive(Debug, Clone)]
pub enum MediaKind {
    StillImage,
    #[allow(dead_code)]
    Video {
        fps: f64,
        total_frames: u64,
    },
}

/// A single decoded linear-light frame ready for zero-conversion GPU upload (`Rgba16Float`).
#[derive(Debug, Clone)]
pub struct Frame {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    /// Interleaved RGBA half-float pixels in linear light (`width * height * 4` elements).
    pub linear_rgba_f16: Vec<f16>,
    pub source_bit_depth: u8,
    pub source_name: String,
    pub source_path: Option<PathBuf>,
}

impl Frame {
    pub fn as_bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.linear_rgba_f16)
    }

    pub fn megapixels(&self) -> f32 {
        (self.width as f32 * self.height as f32) / 1_000_000.0
    }

    /// Sample a single linear RGB pixel at normalized UV `[0.0..=1.0]` for the Eyedropper tool.
    pub fn sample_linear_rgb(&self, u: f32, v: f32) -> [f32; 3] {
        if self.width == 0 || self.height == 0 {
            return [0.0, 0.0, 0.0];
        }
        let x = ((u.clamp(0.0, 1.0) * (self.width - 1) as f32).round() as u32).min(self.width - 1);
        let y = ((v.clamp(0.0, 1.0) * (self.height - 1) as f32).round() as u32).min(self.height - 1);
        let idx = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        [
            self.linear_rgba_f16[idx].to_f32(),
            self.linear_rgba_f16[idx + 1].to_f32(),
            self.linear_rgba_f16[idx + 2].to_f32(),
        ]
    }

    /// Downsamples the frame into a fixed `grid_w x grid_h` linear RGB grid
    /// for real-time RGB Parade waveform and Histogram scopes.
    pub fn downsample_grid_linear_rgb(
        &self,
        target_w: usize,
        target_h: usize,
    ) -> (usize, usize, Vec<[f32; 3]>) {
        if self.width == 0 || self.height == 0 || target_w == 0 || target_h == 0 {
            return (0, 0, Vec::new());
        }
        let gw = target_w.min(self.width as usize);
        let gh = target_h.min(self.height as usize);
        let mut out = Vec::with_capacity(gw * gh);
        for gy in 0..gh {
            let y = (gy * self.height as usize) / gh;
            let row_offset = y * self.width as usize;
            for gx in 0..gw {
                let x = (gx * self.width as usize) / gw;
                let base = (row_offset + x) * 4;
                out.push([
                    self.linear_rgba_f16[base].to_f32(),
                    self.linear_rgba_f16[base + 1].to_f32(),
                    self.linear_rgba_f16[base + 2].to_f32(),
                ]);
            }
        }
        (gw, gh, out)
    }

    /// Evenly subsamples linear RGB pixels for fast real-time Histogram computation.
    #[allow(dead_code)]
    pub fn subsample_linear_rgb(&self, target_samples: usize) -> Vec<[f32; 3]> {
        let total = (self.width as usize).saturating_mul(self.height as usize);
        if total == 0 {
            return Vec::new();
        }
        let stride = (total / target_samples.max(1)).max(1);
        let mut samples = Vec::with_capacity((total / stride) + 1);
        let mut px = 0usize;
        while px < total {
            let base = px * 4;
            samples.push([
                self.linear_rgba_f16[base].to_f32(),
                self.linear_rgba_f16[base + 1].to_f32(),
                self.linear_rgba_f16[base + 2].to_f32(),
            ]);
            px += stride;
        }
        samples
    }
}

/// Abstraction over still images and future video decoders (e.g. FFmpeg).
pub trait MediaSource {
    fn kind(&self) -> MediaKind;
    fn current_frame(&self) -> Arc<Frame>;
    #[allow(dead_code)]
    fn seek_frame(&mut self, _frame_index: u64) -> Result<(), String> {
        Ok(())
    }
}

/// Still-image implementation of `MediaSource`.
pub struct StillImageSource {
    frame: Arc<Frame>,
}

impl StillImageSource {
    pub fn new(frame: Frame) -> Self {
        Self {
            frame: Arc::new(frame),
        }
    }
}

impl MediaSource for StillImageSource {
    fn kind(&self) -> MediaKind {
        MediaKind::StillImage
    }

    fn current_frame(&self) -> Arc<Frame> {
        Arc::clone(&self.frame)
    }
}

/// Load an image file (PNG, JPEG, TIFF, WebP, BMP) into a linear `Rgba16Float` `Frame`.
pub fn load_image(path: &Path) -> Result<Frame, String> {
    let reader = ImageReader::open(path)
        .map_err(|e| format!("Gagal membuka file '{}': {e}", path.display()))?
        .with_guessed_format()
        .map_err(|e| format!("Gagal mendeteksi format gambar '{}': {e}", path.display()))?;

    let dyn_img = reader
        .decode()
        .map_err(|e| format!("Gagal decode gambar '{}': {e}", path.display()))?;

    let source_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled")
        .to_string();

    Ok(dynamic_image_to_frame(
        dyn_img,
        source_name,
        Some(path.to_path_buf()),
    ))
}

fn dynamic_image_to_frame(
    img: DynamicImage,
    source_name: String,
    source_path: Option<PathBuf>,
) -> Frame {
    let is_16bit = matches!(
        img,
        DynamicImage::ImageLuma16(_)
            | DynamicImage::ImageLumaA16(_)
            | DynamicImage::ImageRgb16(_)
            | DynamicImage::ImageRgba16(_)
    );

    let (width, height, linear_rgba_f16, source_bit_depth) = if is_16bit {
        let rgba16 = img.to_rgba16();
        let (w, h) = rgba16.dimensions();
        let mut out = Vec::with_capacity((w as usize) * (h as usize) * 4);
        for px in rgba16.pixels() {
            let r = srgb_to_linear_channel(px[0] as f32 / 65535.0);
            let g = srgb_to_linear_channel(px[1] as f32 / 65535.0);
            let b = srgb_to_linear_channel(px[2] as f32 / 65535.0);
            let a = px[3] as f32 / 65535.0;
            out.push(f16::from_f32(r));
            out.push(f16::from_f32(g));
            out.push(f16::from_f32(b));
            out.push(f16::from_f32(a));
        }
        (w, h, out, 16)
    } else {
        // Fast 256-entry sRGB -> linear f16 LUT for 8-bit images
        let lut: [f16; 256] = std::array::from_fn(|i| {
            f16::from_f32(srgb_to_linear_channel(i as f32 / 255.0))
        });
        let alpha_lut: [f16; 256] = std::array::from_fn(|i| f16::from_f32(i as f32 / 255.0));

        let rgba8 = img.to_rgba8();
        let (w, h) = rgba8.dimensions();
        let mut out = Vec::with_capacity((w as usize) * (h as usize) * 4);
        for px in rgba8.pixels() {
            out.push(lut[px[0] as usize]);
            out.push(lut[px[1] as usize]);
            out.push(lut[px[2] as usize]);
            out.push(alpha_lut[px[3] as usize]);
        }
        (w, h, out, 8)
    };

    Frame {
        id: next_frame_id(),
        width,
        height,
        linear_rgba_f16,
        source_bit_depth,
        source_name,
        source_path,
    }
}

/// Save rendered 8-bit RGBA image data to PNG, JPEG, TIFF, WebP, or BMP.
/// Designed to run cleanly on a background worker thread without extra full-frame copies.
pub fn save_rgba8_image(
    path: &Path,
    width: u32,
    height: u32,
    rgba_bytes: Vec<u8>,
) -> Result<(), String> {
    let expected_len = (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4);
    if rgba_bytes.len() != expected_len {
        return Err("Ukuran buffer RGBA tidak sesuai dimensi gambar".to_string());
    }

    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "png".to_string());

    match ext.as_str() {
        "jpg" | "jpeg" => {
            let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
            for px in rgba_bytes.chunks_exact(4) {
                rgb.push(px[0]);
                rgb.push(px[1]);
                rgb.push(px[2]);
            }
            let file = std::fs::File::create(path)
                .map_err(|e| format!("Gagal membuat file '{}': {e}", path.display()))?;
            let mut writer = std::io::BufWriter::new(file);
            let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, 95);
            encoder
                .write_image(&rgb, width, height, image::ExtendedColorType::Rgb8)
                .map_err(|e| format!("Gagal encode JPEG: {e}"))?;
        }
        "tif" | "tiff" => {
            let rgba_img = RgbaImage::from_raw(width, height, rgba_bytes)
                .ok_or_else(|| "Buffer RGBA tidak valid".to_string())?;
            rgba_img
                .save_with_format(path, ImageFormat::Tiff)
                .map_err(|e| format!("Gagal menyimpan TIFF: {e}"))?;
        }
        "webp" => {
            let rgba_img = RgbaImage::from_raw(width, height, rgba_bytes)
                .ok_or_else(|| "Buffer RGBA tidak valid".to_string())?;
            rgba_img
                .save_with_format(path, ImageFormat::WebP)
                .map_err(|e| format!("Gagal menyimpan WebP: {e}"))?;
        }
        "bmp" => {
            let rgba_img = RgbaImage::from_raw(width, height, rgba_bytes)
                .ok_or_else(|| "Buffer RGBA tidak valid".to_string())?;
            rgba_img
                .save_with_format(path, ImageFormat::Bmp)
                .map_err(|e| format!("Gagal menyimpan BMP: {e}"))?;
        }
        _ => {
            // Fast lossless PNG encoding (3-5x faster than default zlib while remaining 100% lossless)
            let file = std::fs::File::create(path)
                .map_err(|e| format!("Gagal membuat file '{}': {e}", path.display()))?;
            let mut writer = std::io::BufWriter::new(file);
            let encoder = image::codecs::png::PngEncoder::new_with_quality(
                &mut writer,
                image::codecs::png::CompressionType::Fast,
                image::codecs::png::FilterType::Adaptive,
            );
            encoder
                .write_image(&rgba_bytes, width, height, image::ExtendedColorType::Rgba8)
                .map_err(|e| format!("Gagal encode PNG: {e}"))?;
        }
    }

    Ok(())
}

/// Generate a procedural high-dynamic-range-inspired landscape + color checker
/// sample image so users can explore grading tools right on startup.
pub fn generate_sample_frame() -> Frame {
    let width = 1280u32;
    let height = 800u32;
    let mut out = Vec::with_capacity((width as usize) * (height as usize) * 4);

    // Classic color-checker inspired patches (sRGB) for the bottom calibration bar
    let patches: [[f32; 3]; 12] = [
        [0.45, 0.32, 0.26], // Dark skin
        [0.76, 0.58, 0.50], // Light skin
        [0.36, 0.48, 0.62], // Blue sky
        [0.34, 0.42, 0.26], // Foliage
        [0.52, 0.50, 0.70], // Blue flower
        [0.40, 0.74, 0.67], // Bluish green
        [0.84, 0.49, 0.18], // Orange
        [0.29, 0.36, 0.66], // Purplish blue
        [0.76, 0.33, 0.38], // Moderate red
        [0.62, 0.74, 0.25], // Yellow green
        [0.92, 0.78, 0.14], // Yellow
        [0.73, 0.33, 0.58], // Magenta
    ];

    for y in 0..height {
        let v = y as f32 / (height - 1) as f32;
        for x in 0..width {
            let u = x as f32 / (width - 1) as f32;

            // Bottom calibration strip (bottom 12% of frame)
            let srgb = if v > 0.88 {
                let bar_v = (v - 0.88) / 0.12;
                if bar_v < 0.08 {
                    [0.08, 0.08, 0.09]
                } else if bar_v < 0.55 {
                    let step = (u * 12.0).floor().min(11.0) / 11.0;
                    let g = 0.03 + step * 0.94;
                    [g, g, g]
                } else {
                    let idx = ((u * 12.0).floor() as usize).min(11);
                    patches[idx]
                }
            } else {
                let sky_v = (v / 0.88).clamp(0.0, 1.0);
                let horizon = 0.56;

                let sun_x = 0.68;
                let sun_y = 0.34;
                let dx = (u - sun_x) * (width as f32 / height as f32);
                let dy = sky_v - sun_y;
                let sun_dist = (dx * dx + dy * dy).sqrt();

                let t_sky = (sky_v / horizon).clamp(0.0, 1.0);
                let mut r = 0.12 + 0.76 * t_sky.powf(1.4);
                let mut g = 0.20 + 0.44 * t_sky.powf(1.2);
                let mut b = 0.46 + 0.10 * (1.0 - t_sky) - 0.18 * t_sky.powf(2.0);

                let glow = (-sun_dist * 4.5).exp();
                r += glow * 0.55;
                g += glow * 0.38;
                b += glow * 0.15;
                if sun_dist < 0.055 {
                    let core = 1.0 - (sun_dist / 0.055).powf(2.0);
                    r += core * 0.45;
                    g += core * 0.40;
                    b += core * 0.30;
                }

                let ridge1 = horizon
                    - 0.16 * (u * 5.2 + 0.4).sin().abs() * (0.4 + 0.6 * (u * 2.1).cos().abs())
                    - 0.04 * (u * 17.0).sin().abs();
                let ridge2 = horizon + 0.02
                    - 0.13 * (u * 3.7 + 1.8).sin().abs()
                    - 0.03 * (u * 11.5).cos().abs();

                if sky_v > ridge1 && sky_v <= horizon + 0.03 {
                    let fog = ((sky_v - ridge1) / 0.22).clamp(0.0, 1.0);
                    r = 0.24 * (1.0 - fog) + 0.42 * fog;
                    g = 0.22 * (1.0 - fog) + 0.34 * fog;
                    b = 0.34 * (1.0 - fog) + 0.44 * fog;
                }

                if sky_v > ridge2 && sky_v <= horizon + 0.05 {
                    let shade = 0.5 + 0.5 * ((u * 9.0 + sky_v * 5.0).sin());
                    r = 0.11 + 0.08 * shade;
                    g = 0.15 + 0.09 * shade;
                    b = 0.16 + 0.06 * shade;
                }

                if sky_v > horizon + 0.03 {
                    let lake_t = ((sky_v - (horizon + 0.03)) / (1.0 - horizon)).clamp(0.0, 1.0);
                    let ripple = (u * 45.0 + lake_t * 30.0).sin() * 0.015 * (1.0 - lake_t * 0.5);
                    let refl_dx = (u + ripple - sun_x) * (width as f32 / height as f32);
                    let sun_streak = (-refl_dx.abs() * 14.0).exp() * (1.0 - lake_t * 0.5);

                    r = 0.10 + 0.38 * (1.0 - lake_t) + sun_streak * 0.55;
                    g = 0.15 + 0.26 * (1.0 - lake_t) + sun_streak * 0.36;
                    b = 0.24 + 0.14 * (1.0 - lake_t) + sun_streak * 0.12;

                    let shore = 0.88 - 0.18 * (1.0 - (u * 2.0 - 1.0).abs()).powf(2.0);
                    if sky_v > shore + 0.10 {
                        r *= 0.25;
                        g *= 0.28;
                        b *= 0.24;
                    }
                }

                [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]
            };

            out.push(f16::from_f32(srgb_to_linear_channel(srgb[0])));
            out.push(f16::from_f32(srgb_to_linear_channel(srgb[1])));
            out.push(f16::from_f32(srgb_to_linear_channel(srgb[2])));
            out.push(f16::from_f32(1.0));
        }
    }

    Frame {
        id: next_frame_id(),
        width,
        height,
        linear_rgba_f16: out,
        source_bit_depth: 16,
        source_name: "Sample Landscape & Chart".to_string(),
        source_path: None,
    }
}
