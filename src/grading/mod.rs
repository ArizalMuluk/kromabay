use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};

/// Non-destructive serial node bypass toggles matching the Resolve Node Graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayerVisibility {
    pub white_balance: bool,
    pub tone_light: bool,
    pub color_wheels: bool,
    pub color_presence: bool,
    pub curves: bool,
}

impl Default for LayerVisibility {
    fn default() -> Self {
        Self {
            white_balance: true,
            tone_light: true,
            color_wheels: true,
            color_presence: true,
            curves: true,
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

pub const MAX_CURVE_POINTS: usize = 12;

/// Selects which Tone Curve channel is active in the Curves Deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurveChannelId {
    Master,
    Red,
    Green,
    Blue,
}

/// Fixed-capacity monotone cubic Hermite spline curve (up to 12 control points, Copy, zero heap alloc).
/// Serializes cleanly as a compact JSON array of `[x, y]` pairs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveChannel {
    pub len: u8,
    pub pts: [[f32; 2]; MAX_CURVE_POINTS],
}

impl Default for CurveChannel {
    fn default() -> Self {
        Self::linear()
    }
}

impl CurveChannel {
    pub const fn linear() -> Self {
        let mut pts = [[0.0, 0.0]; MAX_CURVE_POINTS];
        pts[0] = [0.0, 0.0];
        pts[1] = [1.0, 1.0];
        Self { len: 2, pts }
    }

    pub fn from_points(input: &[[f32; 2]]) -> Self {
        if input.len() < 2 {
            return Self::linear();
        }
        let mut sorted: Vec<[f32; 2]> = input
            .iter()
            .take(MAX_CURVE_POINTS)
            .map(|&[x, y]| [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)])
            .collect();
        sorted.sort_by(|a, b| a[0].total_cmp(&b[0]));
        // Ensure strictly ascending X with minimal spacing
        for i in 1..sorted.len() {
            if sorted[i][0] <= sorted[i - 1][0] + 0.01 {
                sorted[i][0] = (sorted[i - 1][0] + 0.01).min(1.0);
            }
        }
        // Keep endpoints pinned to X=0.0 and X=1.0
        sorted[0][0] = 0.0;
        let last = sorted.len() - 1;
        sorted[last][0] = 1.0;

        let mut pts = [[0.0, 0.0]; MAX_CURVE_POINTS];
        for (i, &pt) in sorted.iter().enumerate() {
            pts[i] = pt;
        }
        Self {
            len: sorted.len() as u8,
            pts,
        }
    }

    pub fn points(&self) -> &[[f32; 2]] {
        &self.pts[..(self.len as usize).clamp(2, MAX_CURVE_POINTS)]
    }

    pub fn is_linear(&self) -> bool {
        let pts = self.points();
        for &[x, y] in pts {
            if (y - x).abs() > 1e-4 {
                return false;
            }
        }
        true
    }

    /// Adds a new interior control point at `(x, y)` in sorted X order, returning its index.
    pub fn add_point(&mut self, x: f32, y: f32) -> Option<usize> {
        let n = self.len as usize;
        if n >= MAX_CURVE_POINTS {
            return None;
        }
        let cx = x.clamp(0.02, 0.98);
        let cy = y.clamp(0.0, 1.0);
        // Reject if too close horizontally to an existing point
        for i in 0..n {
            if (self.pts[i][0] - cx).abs() < 0.025 {
                return None;
            }
        }
        let mut insert_at = n;
        for i in 0..n {
            if cx < self.pts[i][0] {
                insert_at = i;
                break;
            }
        }
        for i in (insert_at..n).rev() {
            self.pts[i + 1] = self.pts[i];
        }
        self.pts[insert_at] = [cx, cy];
        self.len = (n + 1) as u8;
        Some(insert_at)
    }

    /// Moves control point `idx`, keeping endpoints pinned to X=0/X=1 and interior points ordered.
    pub fn move_point(&mut self, idx: usize, x: f32, y: f32) {
        let n = self.len as usize;
        if idx >= n {
            return;
        }
        let cy = y.clamp(0.0, 1.0);
        if idx == 0 {
            self.pts[0] = [0.0, cy];
        } else if idx == n - 1 {
            self.pts[idx] = [1.0, cy];
        } else {
            let min_x = self.pts[idx - 1][0] + 0.02;
            let max_x = self.pts[idx + 1][0] - 0.02;
            self.pts[idx] = [x.clamp(min_x, max_x), cy];
        }
    }

    /// Removes an interior control point (endpoints 0 and len-1 cannot be removed).
    pub fn remove_point(&mut self, idx: usize) -> bool {
        let n = self.len as usize;
        if n <= 2 || idx == 0 || idx >= n - 1 {
            return false;
        }
        for i in idx..(n - 1) {
            self.pts[i] = self.pts[i + 1];
        }
        self.pts[n - 1] = [0.0, 0.0];
        self.len = (n - 1) as u8;
        true
    }

    /// Fritsch-Carlson monotone cubic Hermite spline evaluation (zero overshoot, smooth S-curves).
    pub fn evaluate(&self, x: f32) -> f32 {
        let pts = self.points();
        let n = pts.len();
        let x = x.clamp(0.0, 1.0);
        if x <= pts[0][0] {
            return pts[0][1].clamp(0.0, 1.0);
        }
        if x >= pts[n - 1][0] {
            return pts[n - 1][1].clamp(0.0, 1.0);
        }
        if n == 2 {
            let h = (pts[1][0] - pts[0][0]).max(1e-5);
            let t = (x - pts[0][0]) / h;
            return mix(pts[0][1], pts[1][1], t).clamp(0.0, 1.0);
        }

        let mut d = [0.0f32; MAX_CURVE_POINTS];
        let mut m = [0.0f32; MAX_CURVE_POINTS];
        for k in 0..(n - 1) {
            let h = (pts[k + 1][0] - pts[k][0]).max(1e-5);
            d[k] = (pts[k + 1][1] - pts[k][1]) / h;
        }
        m[0] = d[0];
        m[n - 1] = d[n - 2];
        for k in 1..(n - 1) {
            if d[k - 1] * d[k] <= 0.0 {
                m[k] = 0.0;
            } else {
                m[k] = 0.5 * (d[k - 1] + d[k]);
            }
        }
        for k in 0..(n - 1) {
            if d[k].abs() < 1e-6 {
                m[k] = 0.0;
                m[k + 1] = 0.0;
            } else {
                let alpha = m[k] / d[k];
                let beta = m[k + 1] / d[k];
                let sq = alpha * alpha + beta * beta;
                if sq > 9.0 {
                    let tau = 3.0 / sq.sqrt();
                    m[k] = tau * alpha * d[k];
                    m[k + 1] = tau * beta * d[k];
                }
            }
        }

        let mut seg = n - 2;
        for k in 0..(n - 1) {
            if x <= pts[k + 1][0] {
                seg = k;
                break;
            }
        }
        let h = (pts[seg + 1][0] - pts[seg][0]).max(1e-5);
        let t = ((x - pts[seg][0]) / h).clamp(0.0, 1.0);
        let t2 = t * t;
        let t3 = t2 * t;
        let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
        let h10 = t3 - 2.0 * t2 + t;
        let h01 = -2.0 * t3 + 3.0 * t2;
        let h11 = t3 - t2;
        (h00 * pts[seg][1] + h10 * h * m[seg] + h01 * pts[seg + 1][1] + h11 * h * m[seg + 1])
            .clamp(0.0, 1.0)
    }

    /// Quick studio curve presets
    pub fn preset_soft_s() -> Self {
        Self::from_points(&[[0.0, 0.0], [0.25, 0.21], [0.75, 0.79], [1.0, 1.0]])
    }

    pub fn preset_film_matte() -> Self {
        Self::from_points(&[[0.0, 0.055], [0.22, 0.19], [0.76, 0.80], [1.0, 0.96]])
    }

    pub fn preset_punch_s() -> Self {
        Self::from_points(&[[0.0, 0.0], [0.22, 0.14], [0.50, 0.50], [0.78, 0.86], [1.0, 1.0]])
    }
}

impl Serialize for CurveChannel {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.points().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for CurveChannel {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let pts = Vec::<[f32; 2]>::deserialize(deserializer)?;
        Ok(Self::from_points(&pts))
    }
}

/// 4-channel Custom Tone Curves (Master Y + R / G / B) matching DaVinci Resolve Custom Curves.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToneCurves {
    pub master: CurveChannel,
    pub red: CurveChannel,
    pub green: CurveChannel,
    pub blue: CurveChannel,
}

impl Default for ToneCurves {
    fn default() -> Self {
        Self::linear()
    }
}

impl ToneCurves {
    pub const fn linear() -> Self {
        Self {
            master: CurveChannel::linear(),
            red: CurveChannel::linear(),
            green: CurveChannel::linear(),
            blue: CurveChannel::linear(),
        }
    }

    pub fn is_linear(&self) -> bool {
        self.master.is_linear()
            && self.red.is_linear()
            && self.green.is_linear()
            && self.blue.is_linear()
    }

    pub fn channel(&self, id: CurveChannelId) -> &CurveChannel {
        match id {
            CurveChannelId::Master => &self.master,
            CurveChannelId::Red => &self.red,
            CurveChannelId::Green => &self.green,
            CurveChannelId::Blue => &self.blue,
        }
    }

    pub fn channel_mut(&mut self, id: CurveChannelId) -> &mut CurveChannel {
        match id {
            CurveChannelId::Master => &mut self.master,
            CurveChannelId::Red => &mut self.red,
            CurveChannelId::Green => &mut self.green,
            CurveChannelId::Blue => &mut self.blue,
        }
    }

    /// Bakes all 4 channels into a 256-entry `[master, red, green, blue]` LUT for GPU & CPU parity.
    pub fn bake_lut_rgba(&self) -> [[f32; 4]; 256] {
        let mut lut = [[0.0f32; 4]; 256];
        for (i, slot) in lut.iter_mut().enumerate() {
            let x = i as f32 / 255.0;
            *slot = [
                self.master.evaluate(x),
                self.red.evaluate(x),
                self.green.evaluate(x),
                self.blue.evaluate(x),
            ];
        }
        lut
    }
}

#[inline]
fn sample_curve_lut_ch(lut: &[[f32; 4]; 256], x: f32, ch: usize) -> f32 {
    let f = x.clamp(0.0, 1.0) * 255.0;
    let i0 = (f.floor() as usize).min(255);
    let i1 = (i0 + 1).min(255);
    let frac = f - i0 as f32;
    mix(lut[i0][ch], lut[i1][ch], frac)
}

/// Core color grading parameters for basic adjustments, 4-way Color Wheels, and Custom Tone Curves.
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
    /// Custom Tone Curves (Master Y + R / G / B monotone cubic splines)
    pub curves: ToneCurves,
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
            curves: ToneCurves::linear(),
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

    pub fn has_curves_grade(&self) -> bool {
        !self.curves.is_linear()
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
        if !vis.curves {
            out.curves = ToneCurves::linear();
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
                "Kodak 2383 Matte",
                GradeParams {
                    highlights: -18.0,
                    shadows: 8.0,
                    temperature: 8.0,
                    vibrance: 10.0,
                    saturation: -8.0,
                    lift: ColorWheel {
                        x: -0.10,
                        y: -0.14,
                        luma: 0.0,
                    },
                    gain: ColorWheel {
                        x: 0.14,
                        y: 0.08,
                        luma: 0.02,
                    },
                    curves: ToneCurves {
                        master: CurveChannel::preset_film_matte(),
                        red: CurveChannel::from_points(&[[0.0, 0.0], [0.65, 0.67], [1.0, 0.99]]),
                        green: CurveChannel::linear(),
                        blue: CurveChannel::from_points(&[[0.0, 0.03], [0.50, 0.49], [1.0, 0.93]]),
                    },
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
            version: 3,
            params,
        }
    }
}

/// GPU-aligned uniform buffer struct matching `shader.wgsl` (4224 bytes, 16-byte aligned).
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
    /// Bitflags: bit 0 = bypass, bit 1 = split_enabled, bit 2 = output_linear, bit 3 = curves_active
    pub flags: u32,
    // vec4 #3: image bounds in normalized canvas coordinates [min_x, min_y, max_x, max_y]
    pub img_rect: [f32; 4],
    // vec4 #4..#7: precomputed Primaries Color Wheels [dR, dG, dB, master_luma]
    pub lift: [f32; 4],
    pub gamma: [f32; 4],
    pub gain: [f32; 4],
    pub offset: [f32; 4],
    // 256-entry 1D Tone Curve LUT: [master_y, red, green, blue]
    pub curve_lut: [[f32; 4]; 256],
}

impl GradeUniforms {
    pub const FLAG_BYPASS: u32 = 1 << 0;
    pub const FLAG_SPLIT: u32 = 1 << 1;
    pub const FLAG_OUTPUT_LINEAR: u32 = 1 << 2;
    pub const FLAG_CURVES: u32 = 1 << 3;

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
        let curves_active = params.has_curves_grade();
        let curve_lut = if curves_active {
            flags |= Self::FLAG_CURVES;
            params.curves.bake_lut_rgba()
        } else {
            [[0.0; 4]; 256]
        };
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
            curve_lut,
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

/// Real-time BT.709 Cb/Cr Vectorscope density grid (DaVinci Resolve Scopes).
#[derive(Debug, Clone)]
pub struct VectorscopeData {
    pub size: usize,
    pub bins: Vec<u16>,
    pub max_density: u16,
}

impl Default for VectorscopeData {
    fn default() -> Self {
        let size = 64;
        Self {
            size,
            bins: vec![0; size * size],
            max_density: 1,
        }
    }
}

/// Converts sRGB `[r, g, b]` in `0..=1` to normalized BT.709 chroma coordinates `(u, v)` in `-1..=1`
/// where `u = 2 * Cb` (horizontal) and `v = 2 * Cr` (vertical, `+v` up).
#[inline]
pub fn srgb_to_bt709_uv(rgb: [f32; 3]) -> [f32; 2] {
    let cb = -0.114_572 * rgb[0] - 0.385_428 * rgb[1] + 0.5 * rgb[2];
    let cr = 0.5 * rgb[0] - 0.454_153 * rgb[1] - 0.045_847 * rgb[2];
    [(cb * 2.0).clamp(-1.0, 1.0), (cr * 2.0).clamp(-1.0, 1.0)]
}

/// Computes Histogram, RGB Parade, and BT.709 Vectorscope in a single fast pass.
pub fn compute_scopes(
    grid_w: usize,
    grid_h: usize,
    linear_grid: &[[f32; 3]],
    params: &GradeParams,
    bypass: bool,
) -> (HistogramData, ParadeData, VectorscopeData) {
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
    let vs_size = 64usize;
    let mut vscope = VectorscopeData {
        size: vs_size,
        bins: vec![0; vs_size * vs_size],
        max_density: 1,
    };

    if grid_w == 0 || grid_h == 0 || linear_grid.len() < grid_w * grid_h {
        return (hist, parade, vscope);
    }

    let curve_lut = (!bypass && params.has_curves_grade()).then(|| params.curves.bake_lut_rgba());
    let mut max_d = 1u16;
    let mut max_vs = 1u16;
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
                apply_grade_cpu_with_lut(lin, params, curve_lut.as_ref())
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

            let uv = srgb_to_bt709_uv(srgb);
            let vx = (((uv[0] * 0.5 + 0.5) * (vs_size - 1) as f32).round() as usize)
                .min(vs_size - 1);
            let vy = (((0.5 - uv[1] * 0.5) * (vs_size - 1) as f32).round() as usize)
                .min(vs_size - 1);
            let iv = vy * vs_size + vx;
            vscope.bins[iv] = vscope.bins[iv].saturating_add(1);
            // Ignore dead-center neutral spike when normalizing chroma phosphor brightness
            let dist2 = uv[0] * uv[0] + uv[1] * uv[1];
            if dist2 > 0.0025 {
                max_vs = max_vs.max(vscope.bins[iv]);
            }
        }
    }

    if max_vs <= 1 {
        for &c in &vscope.bins {
            max_vs = max_vs.max(c);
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
    vscope.max_density = max_vs.max(1);

    (hist, parade, vscope)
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
    let lut = params.has_curves_grade().then(|| params.curves.bake_lut_rgba());
    apply_grade_cpu_with_lut(linear_rgb, params, lut.as_ref())
}

fn apply_grade_cpu_with_lut(
    linear_rgb: [f32; 3],
    params: &GradeParams,
    curve_lut: Option<&[[f32; 4]; 256]>,
) -> [f32; 3] {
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

    let mut out = [
        p[0].clamp(0.0, 1.0),
        p[1].clamp(0.0, 1.0),
        p[2].clamp(0.0, 1.0),
    ];

    // 9. Custom Tone Curves (Master Y -> per-channel R, G, B via 256-entry LUT)
    if let Some(lut) = curve_lut {
        for i in 0..3 {
            let m = sample_curve_lut_ch(lut, out[i], 0);
            out[i] = sample_curve_lut_ch(lut, m, i + 1);
        }
    }

    out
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
        assert_eq!(std::mem::size_of::<GradeUniforms>(), 4224);
    }

    #[test]
    fn curve_linear_is_identity() {
        let c = CurveChannel::linear();
        assert!(c.is_linear());
        for i in 0..=20 {
            let x = i as f32 / 20.0;
            assert!((c.evaluate(x) - x).abs() < 1e-5);
        }
    }

    #[test]
    fn curve_monotone_cubic_has_no_overshoot() {
        let c = CurveChannel::from_points(&[[0.0, 0.0], [0.25, 0.15], [0.75, 0.85], [1.0, 1.0]]);
        let mut prev = -1.0f32;
        for i in 0..=100 {
            let y = c.evaluate(i as f32 / 100.0);
            assert!(y >= prev - 1e-5, "curve must remain monotonic: {y} < {prev}");
            prev = y;
        }
    }

    #[test]
    fn curve_matte_lifts_black_floor() {
        let params = GradeParams {
            curves: ToneCurves {
                master: CurveChannel::preset_film_matte(),
                ..ToneCurves::linear()
            },
            ..GradeParams::neutral()
        };
        let black = apply_grade_cpu([0.0, 0.0, 0.0], &params);
        assert!(black[0] > 0.04, "film matte curve should lift pure black");
    }

    #[test]
    fn vectorscope_places_pure_red_in_red_quadrant() {
        let uv = srgb_to_bt709_uv([1.0, 0.0, 0.0]);
        assert!(uv[0] < 0.0 && uv[1] > 0.9, "pure red should sit at top-left Cr+ quadrant: {uv:?}");
    }

    #[test]
    fn layer_visibility_mutes_selected_groups() {
        let p = GradeParams::built_in_presets()[6].1; // Kodak 2383 Matte (uses wheels + curves)
        let muted = p.with_visibility(LayerVisibility {
            white_balance: true,
            tone_light: true,
            color_wheels: false,
            color_presence: true,
            curves: false,
        });
        assert!(muted.lift.is_neutral());
        assert!(muted.curves.is_linear());
        assert_eq!(muted.highlights, p.highlights);
    }

    #[test]
    fn histogram_populates_bins() {
        let samples = vec![[0.18, 0.18, 0.18]; 64];
        let h = HistogramData::compute(&samples, &GradeParams::neutral(), false);
        assert!(h.max_count >= 64);
    }

    #[test]
    fn scopes_compute_parade_histogram_and_vectorscope() {
        let grid = vec![[0.5, 0.2, 0.1]; 16 * 8];
        let (h, p, v) = compute_scopes(16, 8, &grid, &GradeParams::neutral(), false);
        assert_eq!(p.width, 16);
        assert_eq!(p.bins, 64);
        assert!(p.max_density >= 8);
        assert!(h.max_count >= 128);
        assert_eq!(v.size, 64);
        assert!(v.max_density >= 1);
    }
}
