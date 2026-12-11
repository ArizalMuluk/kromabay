use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};

/// Non-destructive serial node bypass toggles matching the Resolve Node Graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerVisibility {
    pub white_balance: bool,
    pub tone_light: bool,
    pub color_wheels: bool,
    pub color_presence: bool,
}

impl Default for LayerVisibility {
    fn default() -> Self {
        Self {
            white_balance: true,
            tone_light: true,
            color_wheels: true,
            color_presence: true,
        }
    }
}

/// A single DaVinci Resolve-style Primaries Color Wheel (chroma XY + master luminance ring).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorWheel {
    /// Horizontal chroma vector on the color wheel (-1.0 to +1.0)
    pub x: f32,
    /// Vertical chroma vector on the color wheel (-1.0 to +1.0, positive = up/Red)
    pub y: f32,
    /// Master luminance ring (-1.0 to +1.0)
    pub luma: f32,
}

impl Default for ColorWheel {
    fn default() -> Self {
        Self::neutral()
    }
}

impl ColorWheel {
    pub const fn neutral() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            luma: 0.0,
        }
    }

    pub fn is_neutral(&self) -> bool {
        self.x.abs() <= 1e-4 && self.y.abs() <= 1e-4 && self.luma.abs() <= 1e-4
    }

    /// Converts wheel XY + master luma into a luminance-preserving `[dR, dG, dB, luma]` vector.
    pub fn to_vec4(&self) -> [f32; 4] {
        let rgb = wheel_xy_to_rgb_delta(self.x, self.y);
        [rgb[0], rgb[1], rgb[2], self.luma.clamp(-1.0, 1.0)]
    }
}

/// Converts HSV (hue in degrees 0..360, sat 0..1, val 0..1) into sRGB `[r, g, b]`.
pub fn hsv_to_rgb(h_deg: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h_deg.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = if h < 1.0 {
        (c, x, 0.0)
    } else if h < 2.0 {
        (x, c, 0.0)
    } else if h < 3.0 {
        (0.0, c, x)
    } else if h < 4.0 {
        (0.0, x, c)
    } else if h < 5.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    [r1 + m, g1 + m, b1 + m]
}

/// Maps a 2D color wheel offset `(x, y)` (unit circle, `+y` = Red at top, clockwise to Yellow/Green/Cyan/Blue/Magenta)
/// to a zero-luminance RGB delta vector so chroma shifts do not alter perceived brightness.
pub fn wheel_xy_to_rgb_delta(x: f32, y: f32) -> [f32; 3] {
    let mag = (x * x + y * y).sqrt().clamp(0.0, 1.0);
    if mag <= 1e-5 {
        return [0.0, 0.0, 0.0];
    }
    let hue_deg = (90.0 - y.atan2(x).to_degrees()).rem_euclid(360.0);
    let pure = hsv_to_rgb(hue_deg, 1.0, 1.0);
    let lum = dot_luma(pure);
    [
        (pure[0] - lum) * mag,
        (pure[1] - lum) * mag,
        (pure[2] - lum) * mag,
    ]
}

/// Core color grading parameters for basic adjustments and 4-way Primaries Color Wheels.
/// Serializable as JSON presets (`#[serde(default)]` preserves compatibility with older presets).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GradeParams {
    /// Exposure adjustment in EV stops (-5.0 to +5.0)
    pub exposure: f32,
    /// Contrast adjustment (-100.0 to +100.0)
    pub contrast: f32,
    /// Highlights recovery/boost (-100.0 to +100.0)
    pub highlights: f32,
    /// Shadows lift/crush (-100.0 to +100.0)
    pub shadows: f32,
    /// Whites endpoint adjustment (-100.0 to +100.0)
    pub whites: f32,
    /// Blacks endpoint adjustment (-100.0 to +100.0)
    pub blacks: f32,
    /// White balance temperature: negative = cooler/blue, positive = warmer/amber (-100.0 to +100.0)
    pub temperature: f32,
    /// White balance tint: negative = green, positive = magenta (-100.0 to +100.0)
    pub tint: f32,
    /// Perceptual vibrance (-100.0 to +100.0)
    pub vibrance: f32,
    /// Global saturation (-100.0 to +100.0)
    pub saturation: f32,
    /// Primaries Lift color wheel (shadows, white-pivoted)
    pub lift: ColorWheel,
    /// Primaries Gamma color wheel (midtones, endpoint-pivoted)
    pub gamma: ColorWheel,
    /// Primaries Gain color wheel (highlights, black-pivoted)
    pub gain: ColorWheel,
    /// Primaries Offset color wheel (global printer-lights shift)
    pub offset: ColorWheel,
}

impl Default for GradeParams {
    fn default() -> Self {
        Self::neutral()
    }
}

impl GradeParams {
    pub const fn neutral() -> Self {
        Self {
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            temperature: 0.0,
            tint: 0.0,
            vibrance: 0.0,
            saturation: 0.0,
            lift: ColorWheel::neutral(),
            gamma: ColorWheel::neutral(),
            gain: ColorWheel::neutral(),
            offset: ColorWheel::neutral(),
        }
    }

    pub fn is_neutral(&self) -> bool {
        *self == Self::neutral()
    }

    pub fn has_wheel_grade(&self) -> bool {
        !self.lift.is_neutral()
            || !self.gamma.is_neutral()
            || !self.gain.is_neutral()
            || !self.offset.is_neutral()
    }

    /// Returns effective parameters after applying non-destructive serial node bypass toggles.
    pub fn with_visibility(&self, vis: LayerVisibility) -> Self {
        let mut out = *self;
        if !vis.white_balance {
            out.temperature = 0.0;
            out.tint = 0.0;
        }
        if !vis.tone_light {
            out.exposure = 0.0;
            out.contrast = 0.0;
            out.highlights = 0.0;
            out.shadows = 0.0;
            out.whites = 0.0;
            out.blacks = 0.0;
        }
        if !vis.color_wheels {
            out.lift = ColorWheel::neutral();
            out.gamma = ColorWheel::neutral();
            out.gain = ColorWheel::neutral();
            out.offset = ColorWheel::neutral();
        }
        if !vis.color_presence {
            out.vibrance = 0.0;
            out.saturation = 0.0;
        }
        out
    }

    /// Built-in starter presets so users can preview looks immediately.
    pub fn built_in_presets() -> Vec<(&'static str, GradeParams)> {
        vec![
            ("Neutral (Reset)", GradeParams::neutral()),
            (
                "Teal & Orange",
                GradeParams {
                    contrast: 18.0,
                    highlights: -15.0,
                    shadows: 10.0,
                    vibrance: 12.0,
                    lift: ColorWheel {
                        x: -0.18,
                        y: -0.26,
                        luma: -0.04,
                    },
                    gamma: ColorWheel {
                        x: 0.10,
                        y: 0.08,
                        luma: 0.02,
                    },
                    gain: ColorWheel {
                        x: 0.24,
                        y: 0.16,
                        luma: 0.04,
                    },
                    ..GradeParams::neutral()
                },
            ),
            (
                "Cinematic Warm",
                GradeParams {
                    exposure: 0.15,
                    contrast: 22.0,
                    highlights: -28.0,
                    shadows: 18.0,
                    whites: 8.0,
                    blacks: -12.0,
                    temperature: 18.0,
                    tint: 4.0,
                    vibrance: 16.0,
                    saturation: -6.0,
                    ..GradeParams::neutral()
                },
            ),
            (
                "Cool Moody",
                GradeParams {
                    exposure: -0.2,
                    contrast: 28.0,
                    highlights: -20.0,
                    shadows: -10.0,
                    whites: -8.0,
                    blacks: -15.0,
                    temperature: -24.0,
                    tint: -6.0,
                    vibrance: 10.0,
                    saturation: -18.0,
                    ..GradeParams::neutral()
                },
            ),
            (
                "Vivid Pop",
                GradeParams {
                    exposure: 0.2,
                    contrast: 15.0,
                    highlights: -10.0,
                    shadows: 20.0,
                    whites: 12.0,
                    blacks: -8.0,
                    temperature: 6.0,
                    tint: 0.0,
                    vibrance: 38.0,
                    saturation: 12.0,
                    ..GradeParams::neutral()
                },
            ),
            (
                "Film Matte",
                GradeParams {
                    exposure: 0.1,
                    contrast: -8.0,
                    highlights: -25.0,
                    shadows: 24.0,
                    whites: -10.0,
                    blacks: 18.0,
                    temperature: 10.0,
                    tint: 5.0,
                    vibrance: -10.0,
                    saturation: -15.0,
                    ..GradeParams::neutral()
                },
            ),
            (
                "High Contrast B&W",
                GradeParams {
                    exposure: 0.1,
                    contrast: 45.0,
                    highlights: -15.0,
                    shadows: 10.0,
                    whites: 20.0,
                    blacks: -22.0,
                    temperature: 0.0,
                    tint: 0.0,
                    vibrance: 0.0,
                    saturation: -100.0,
                    ..GradeParams::neutral()
                },
            ),
        ]
    }
}

/// Named preset file format for saving/loading `.json` looks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GradePreset {
    pub name: String,
    pub version: u32,
    pub params: GradeParams,
}

impl GradePreset {
    pub fn new(name: impl Into<String>, params: GradeParams) -> Self {
        Self {
            name: name.into(),
            version: 2,
            params,
        }
    }
}

/// GPU-aligned uniform buffer struct matching `shader.wgsl` (128 bytes, 16-byte aligned).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct GradeUniforms {
    // vec4 #0
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    // vec4 #1
    pub whites: f32,
    pub blacks: f32,
    pub temperature: f32,
    pub tint: f32,
    // vec4 #2
    pub vibrance: f32,
    pub saturation: f32,
    /// Split-screen wipe position in image UV X [0.0, 1.0]. Pixels with img_uv.x < split_x show original.
    pub split_x: f32,
    /// Bitflags: bit 0 = bypass (show original), bit 1 = split_enabled, bit 2 = output_linear
    pub flags: u32,
    // vec4 #3: image bounds in normalized canvas coordinates [min_x, min_y, max_x, max_y]
    pub img_rect: [f32; 4],
    // vec4 #4..#7: precomputed Primaries Color Wheels [dR, dG, dB, master_luma]
    pub lift: [f32; 4],
    pub gamma: [f32; 4],
    pub gain: [f32; 4],
    pub offset: [f32; 4],
}

impl GradeUniforms {
    pub const FLAG_BYPASS: u32 = 1 << 0;
    pub const FLAG_SPLIT: u32 = 1 << 1;
    pub const FLAG_OUTPUT_LINEAR: u32 = 1 << 2;

    pub fn from_params(
        params: &GradeParams,
        bypass: bool,
        split_enabled: bool,
        split_x: f32,
        output_linear: bool,
        img_rect: [f32; 4],
    ) -> Self {
        let mut flags = 0u32;
        if bypass {
            flags |= Self::FLAG_BYPASS;
        }
        if split_enabled {
            flags |= Self::FLAG_SPLIT;
        }
        if output_linear {
            flags |= Self::FLAG_OUTPUT_LINEAR;
        }
        Self {
            exposure: params.exposure,
            contrast: params.contrast,
            highlights: params.highlights,
            shadows: params.shadows,
            whites: params.whites,
            blacks: params.blacks,
            temperature: params.temperature,
            tint: params.tint,
            vibrance: params.vibrance,
            saturation: params.saturation,
            split_x: split_x.clamp(0.0, 1.0),
            flags,
            img_rect,
            lift: params.lift.to_vec4(),
            gamma: params.gamma.to_vec4(),
            gain: params.gain.to_vec4(),
            offset: params.offset.to_vec4(),
        }
    }
}

/// Real-time 256-bin RGB + Luminance histogram for the Scopes panel.
#[derive(Debug, Clone)]
pub struct HistogramData {
    pub r: [u32; 256],
    pub g: [u32; 256],
    pub b: [u32; 256],
    pub luma: [u32; 256],
    pub max_count: u32,
}

impl Default for HistogramData {
    fn default() -> Self {
        Self {
            r: [0; 256],
            g: [0; 256],
            b: [0; 256],
            luma: [0; 256],
            max_count: 1,
        }
    }
}

#[cfg(test)]
impl HistogramData {
    /// Computes an RGB + Rec.709 luminance histogram from subsampled linear RGB pixels.
    pub fn compute(linear_samples: &[[f32; 3]], params: &GradeParams, bypass: bool) -> Self {
        let mut hist = Self::default();
        for &lin in linear_samples {
            let srgb = if bypass {
                [
                    linear_to_srgb_channel_unclamped(lin[0]).clamp(0.0, 1.0),
                    linear_to_srgb_channel_unclamped(lin[1]).clamp(0.0, 1.0),
                    linear_to_srgb_channel_unclamped(lin[2]).clamp(0.0, 1.0),
                ]
            } else {
                apply_grade_cpu(lin, params)
            };

            let ri = (srgb[0] * 255.0).round().clamp(0.0, 255.0) as usize;
            let gi = (srgb[1] * 255.0).round().clamp(0.0, 255.0) as usize;
            let bi = (srgb[2] * 255.0).round().clamp(0.0, 255.0) as usize;
            let li = (dot_luma(srgb) * 255.0).round().clamp(0.0, 255.0) as usize;

            hist.r[ri] += 1;
            hist.g[gi] += 1;
            hist.b[bi] += 1;
            hist.luma[li] += 1;
        }

        let mut peak = 1u32;
        for i in 2..254 {
            peak = peak
                .max(hist.r[i])
                .max(hist.g[i])
                .max(hist.b[i])
                .max(hist.luma[i]);
        }
        if peak <= 1 {
            for i in 0..256 {
                peak = peak
                    .max(hist.r[i])
                    .max(hist.g[i])
                    .max(hist.b[i])
                    .max(hist.luma[i]);
            }
        }
        hist.max_count = peak.max(1);
        hist
    }
}

/// Real-time RGB Parade waveform data (DaVinci Resolve Scopes).
/// Each channel stores a `width x bins` density grid (column x vertical IRE bucket).
#[derive(Debug, Clone)]
pub struct ParadeData {
    pub width: usize,
    pub bins: usize,
    pub r: Vec<u16>,
    pub g: Vec<u16>,
    pub b: Vec<u16>,
    pub max_density: u16,
}

impl Default for ParadeData {
    fn default() -> Self {
        let width = 96;
        let bins = 64;
        Self {
            width,
            bins,
            r: vec![0; width * bins],
            g: vec![0; width * bins],
            b: vec![0; width * bins],
            max_density: 1,
        }
    }
}

/// Computes both Histogram and RGB Parade in a single fast pass over a downsampled linear RGB grid.
pub fn compute_scopes(
    grid_w: usize,
    grid_h: usize,
    linear_grid: &[[f32; 3]],
    params: &GradeParams,
    bypass: bool,
) -> (HistogramData, ParadeData) {
    let mut hist = HistogramData::default();
    let bins = 64usize;
    let width = grid_w.max(1);
    let mut parade = ParadeData {
        width,
        bins,
        r: vec![0; width * bins],
        g: vec![0; width * bins],
        b: vec![0; width * bins],
        max_density: 1,
    };

    if grid_w == 0 || grid_h == 0 || linear_grid.len() < grid_w * grid_h {
        return (hist, parade);
    }

    let mut max_d = 1u16;
    for y in 0..grid_h {
        let row_base = y * grid_w;
        for x in 0..grid_w {
            let lin = linear_grid[row_base + x];
            let srgb = if bypass {
                [
                    linear_to_srgb_channel_unclamped(lin[0]).clamp(0.0, 1.0),
                    linear_to_srgb_channel_unclamped(lin[1]).clamp(0.0, 1.0),
                    linear_to_srgb_channel_unclamped(lin[2]).clamp(0.0, 1.0),
                ]
            } else {
                apply_grade_cpu(lin, params)
            };

            let ri = (srgb[0] * 255.0).round().clamp(0.0, 255.0) as usize;
            let gi = (srgb[1] * 255.0).round().clamp(0.0, 255.0) as usize;
            let bi = (srgb[2] * 255.0).round().clamp(0.0, 255.0) as usize;
            let li = (dot_luma(srgb) * 255.0).round().clamp(0.0, 255.0) as usize;

            hist.r[ri] += 1;
            hist.g[gi] += 1;
            hist.b[bi] += 1;
            hist.luma[li] += 1;

            let rb = ((srgb[0] * (bins - 1) as f32).round() as usize).min(bins - 1);
            let gb = ((srgb[1] * (bins - 1) as f32).round() as usize).min(bins - 1);
            let bb = ((srgb[2] * (bins - 1) as f32).round() as usize).min(bins - 1);

            let ir = rb * width + x;
            let ig = gb * width + x;
            let ib = bb * width + x;
            parade.r[ir] = parade.r[ir].saturating_add(1);
            parade.g[ig] = parade.g[ig].saturating_add(1);
            parade.b[ib] = parade.b[ib].saturating_add(1);
            max_d = max_d
                .max(parade.r[ir])
                .max(parade.g[ig])
                .max(parade.b[ib]);
        }
    }

    let mut peak = 1u32;
    for i in 2..254 {
        peak = peak
            .max(hist.r[i])
            .max(hist.g[i])
            .max(hist.b[i])
            .max(hist.luma[i]);
    }
    if peak <= 1 {
        for i in 0..256 {
            peak = peak
                .max(hist.r[i])
                .max(hist.g[i])
                .max(hist.b[i])
                .max(hist.luma[i]);
        }
    }
    hist.max_count = peak.max(1);
    parade.max_density = max_d.max(1);

    (hist, parade)
}

/// Rec.709 luminance weights.
const REC709: [f32; 3] = [0.2126, 0.7152, 0.0722];

#[inline]
pub fn srgb_to_linear_channel(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
pub fn linear_to_srgb_channel_unclamped(c: f32) -> f32 {
    if c <= 0.0 {
        0.0
    } else if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a * (1.0 - t) + b * t
}

#[inline]
pub fn dot_luma(rgb: [f32; 3]) -> f32 {
    rgb[0] * REC709[0] + rgb[1] * REC709[1] + rgb[2] * REC709[2]
}

/// CPU implementation of the exact WGSL grading math.
/// Used for live Scopes, Eyedropper color sampling, Gallery swatch previews, and parity tests.
/// Input: linear RGB `[r, g, b]` (0.0..=1.0+ linear light).
/// Output: sRGB `[r, g, b]` clamped to `0.0..=1.0`.
pub fn apply_grade_cpu(linear_rgb: [f32; 3], params: &GradeParams) -> [f32; 3] {
    // 1. Exposure in linear light (EV stops)
    let exp_mult = 2.0_f32.powf(params.exposure);
    let mut rgb = [
        (linear_rgb[0] * exp_mult).max(0.0),
        (linear_rgb[1] * exp_mult).max(0.0),
        (linear_rgb[2] * exp_mult).max(0.0),
    ];

    // 2. White Balance (Temperature & Tint) in linear light, luminance-preserving
    let temp = params.temperature / 100.0;
    let tint = params.tint / 100.0;
    let wb_r = 2.0_f32.powf(temp * 0.40 + tint * 0.15);
    let wb_g = 2.0_f32.powf(-tint * 0.30);
    let wb_b = 2.0_f32.powf(-temp * 0.40 + tint * 0.15);
    let wb_luma = REC709[0] * wb_r + REC709[1] * wb_g + REC709[2] * wb_b;
    rgb[0] *= wb_r / wb_luma;
    rgb[1] *= wb_g / wb_luma;
    rgb[2] *= wb_b / wb_luma;

    // 3. Convert to extended perceptual sRGB for intuitive tonal controls
    let mut p = [
        linear_to_srgb_channel_unclamped(rgb[0]),
        linear_to_srgb_channel_unclamped(rgb[1]),
        linear_to_srgb_channel_unclamped(rgb[2]),
    ];

    // 4. Blacks & Whites endpoint shaping
    let luma0 = dot_luma(p).clamp(0.0, 1.0);
    let blacks_n = params.blacks / 100.0;
    let whites_n = params.whites / 100.0;
    let w_black = (1.0 - luma0).powf(3.0);
    let w_white = luma0.powf(3.0);
    let endpoint_delta = blacks_n * 0.18 * w_black + whites_n * 0.22 * w_white;
    p[0] = (p[0] + endpoint_delta).max(0.0);
    p[1] = (p[1] + endpoint_delta).max(0.0);
    p[2] = (p[2] + endpoint_delta).max(0.0);

    // 5. Shadows & Highlights tonal masks
    let luma1 = dot_luma(p).clamp(0.0, 1.0);
    let shadows_n = params.shadows / 100.0;
    let highlights_n = params.highlights / 100.0;
    let w_shad = (1.0 - luma1).powf(1.8) * (0.2 + 0.8 * smoothstep(0.0, 0.08, luma1));
    let w_high = luma1.powf(1.8) * (0.2 + 0.8 * (1.0 - smoothstep(0.92, 1.0, luma1)));
    let tone_shift = shadows_n * 0.35 * w_shad + highlights_n * 0.35 * w_high;
    let scale = (1.0 + tone_shift / luma1.max(0.05)).clamp(0.2, 4.0);
    let blend = smoothstep(0.0, 0.08, luma1);
    for ch in &mut p {
        let add_v = *ch + tone_shift;
        let mul_v = *ch * scale;
        *ch = mix(add_v, mul_v, blend);
    }

    // 6. Contrast pivoted at perceptual mid-gray (0.5)
    let slope = 2.0_f32.powf(params.contrast / 100.0);
    for ch in &mut p {
        *ch = (*ch - 0.5) * slope + 0.5;
    }

    // 7. Primaries Color Wheels: Lift (shadows) -> Gain (highlights) -> Gamma (midtones) -> Offset
    let lift_v = params.lift.to_vec4();
    let gamma_v = params.gamma.to_vec4();
    let gain_v = params.gain.to_vec4();
    let offset_v = params.offset.to_vec4();

    for i in 0..3 {
        let mut c = p[i];
        // Lift: white-pivoted shadow push
        let l_amt = lift_v[i] * 0.25 + lift_v[3] * 0.25;
        c += l_amt * (1.0 - c);
        // Gain: black-pivoted highlight multiplier
        let g_mult = (1.0 + gain_v[i] * 0.50 + gain_v[3] * 0.60).max(0.1);
        c *= g_mult;
        // Gamma: midtone power curve (0 and 1 anchored)
        let gam_exp = 2.0_f32.powf(-(gamma_v[i] * 0.55 + gamma_v[3] * 0.70));
        c = if c > 0.0 { c.powf(gam_exp) } else { 0.0 };
        // Offset: global printer-lights linear shift
        let o_amt = offset_v[i] * 0.25 + offset_v[3] * 0.30;
        c += o_amt;
        p[i] = c;
    }

    // 8. Vibrance & Saturation
    let luma2 = dot_luma(p);
    let max_c = p[0].max(p[1]).max(p[2]);
    let min_c = p[0].min(p[1]).min(p[2]);
    let cur_sat = (max_c - min_c).clamp(0.0, 1.0);
    let vib_amount = (params.vibrance / 100.0) * (1.0 - cur_sat);
    let sat_factor = (1.0 + (params.saturation / 100.0) + vib_amount).max(0.0);
    for ch in &mut p {
        *ch = mix(luma2, *ch, sat_factor);
    }

    [
        p[0].clamp(0.0, 1.0),
        p[1].clamp(0.0, 1.0),
        p[2].clamp(0.0, 1.0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: [f32; 3], b: [f32; 3], eps: f32) -> bool {
        (a[0] - b[0]).abs() < eps && (a[1] - b[1]).abs() < eps && (a[2] - b[2]).abs() < eps
    }

    #[test]
    fn neutral_grade_is_identity() {
        let samples = [
            [0.0, 0.0, 0.0],
            [0.02, 0.01, 0.03],
            [0.18, 0.18, 0.18],
            [0.8, 0.3, 0.1],
            [1.0, 1.0, 1.0],
        ];
        let neutral = GradeParams::neutral();
        for srgb in samples {
            let lin = [
                srgb_to_linear_channel(srgb[0]),
                srgb_to_linear_channel(srgb[1]),
                srgb_to_linear_channel(srgb[2]),
            ];
            let out = apply_grade_cpu(lin, &neutral);
            assert!(
                approx_eq(out, srgb, 1e-4),
                "expected {:?}, got {:?}",
                srgb,
                out
            );
        }
    }

    #[test]
    fn positive_exposure_brightens() {
        let lin = [0.18, 0.18, 0.18];
        let base = apply_grade_cpu(lin, &GradeParams::neutral());
        let brighter = apply_grade_cpu(
            lin,
            &GradeParams {
                exposure: 1.0,
                ..GradeParams::neutral()
            },
        );
        assert!(brighter[0] > base[0] + 0.1);
    }

    #[test]
    fn desaturation_produces_grayscale() {
        let lin = [0.6, 0.2, 0.1];
        let bw = apply_grade_cpu(
            lin,
            &GradeParams {
                saturation: -100.0,
                ..GradeParams::neutral()
            },
        );
        assert!((bw[0] - bw[1]).abs() < 1e-5);
        assert!((bw[1] - bw[2]).abs() < 1e-5);
    }

    #[test]
    fn warmer_temperature_boosts_red_reduces_blue() {
        let lin = [0.25, 0.25, 0.25];
        let warm = apply_grade_cpu(
            lin,
            &GradeParams {
                temperature: 50.0,
                ..GradeParams::neutral()
            },
        );
        assert!(warm[0] > warm[2] + 0.05);
    }

    #[test]
    fn color_wheel_chroma_preserves_luminance() {
        for &(x, y) in &[(0.0, 1.0), (0.6, 0.4), (-0.5, -0.5), (0.8, -0.2)] {
            let d = wheel_xy_to_rgb_delta(x, y);
            assert!(
                dot_luma(d).abs() < 1e-5,
                "wheel ({x}, {y}) delta {d:?} broke luminance preservation"
            );
        }
    }

    #[test]
    fn lift_affects_shadows_and_preserves_white() {
        let black = apply_grade_cpu(
            [0.0, 0.0, 0.0],
            &GradeParams {
                lift: ColorWheel {
                    x: 0.0,
                    y: 0.0,
                    luma: 0.4,
                },
                ..GradeParams::neutral()
            },
        );
        let white = apply_grade_cpu(
            [1.0, 1.0, 1.0],
            &GradeParams {
                lift: ColorWheel {
                    x: 0.0,
                    y: 0.0,
                    luma: -0.4,
                },
                ..GradeParams::neutral()
            },
        );
        assert!(black[0] > 0.08, "lift should raise black point");
        assert!(
            (white[0] - 1.0).abs() < 1e-4,
            "lift must keep pure white anchored"
        );
    }

    #[test]
    fn gain_affects_highlights_and_preserves_black() {
        let black = apply_grade_cpu(
            [0.0, 0.0, 0.0],
            &GradeParams {
                gain: ColorWheel {
                    x: 0.5,
                    y: 0.5,
                    luma: 0.5,
                },
                ..GradeParams::neutral()
            },
        );
        let mid = apply_grade_cpu(
            [0.25, 0.25, 0.25],
            &GradeParams {
                gain: ColorWheel {
                    x: 0.0,
                    y: 0.8,
                    luma: 0.0,
                },
                ..GradeParams::neutral()
            },
        );
        assert!(black[0].abs() < 1e-5, "gain must keep black anchored");
        assert!(mid[0] > mid[2] + 0.05, "red gain should warm highlights");
    }

    #[test]
    fn preset_json_roundtrip() {
        let preset = GradePreset::new("Test Look", GradeParams::built_in_presets()[1].1);
        let json = serde_json::to_string_pretty(&preset).unwrap();
        let decoded: GradePreset = serde_json::from_str(&json).unwrap();
        assert_eq!(preset.name, decoded.name);
        assert_eq!(preset.params, decoded.params);
    }

    #[test]
    fn uniforms_size_and_alignment() {
        assert_eq!(std::mem::size_of::<GradeUniforms>(), 128);
    }

    #[test]
    fn layer_visibility_mutes_selected_groups() {
        let p = GradeParams::built_in_presets()[1].1; // Teal & Orange (uses color wheels)
        let muted_wheels = p.with_visibility(LayerVisibility {
            white_balance: true,
            tone_light: true,
            color_wheels: false,
            color_presence: true,
        });
        assert!(muted_wheels.lift.is_neutral());
        assert!(muted_wheels.gamma.is_neutral());
        assert!(muted_wheels.gain.is_neutral());
        assert!(muted_wheels.offset.is_neutral());
        assert_eq!(muted_wheels.contrast, p.contrast);
    }

    #[test]
    fn histogram_populates_bins() {
        let samples = vec![[0.18, 0.18, 0.18]; 64];
        let h = HistogramData::compute(&samples, &GradeParams::neutral(), false);
        assert!(h.max_count >= 64);
    }

    #[test]
    fn scopes_compute_parade_and_histogram() {
        let grid = vec![[0.5, 0.2, 0.1]; 16 * 8];
        let (h, p) = compute_scopes(16, 8, &grid, &GradeParams::neutral(), false);
        assert_eq!(p.width, 16);
        assert_eq!(p.bins, 64);
        assert!(p.max_density >= 8);
        assert!(h.max_count >= 128);
    }
}
