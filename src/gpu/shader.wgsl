struct GradeUniforms {
    exposure: f32,
    contrast: f32,
    highlights: f32,
    shadows: f32,

    whites: f32,
    blacks: f32,
    temperature: f32,
    tint: f32,

    vibrance: f32,
    saturation: f32,
    split_x: f32,
    flags: u32,

    img_rect: vec4<f32>,

    // Primaries Color Wheels: [dR, dG, dB, master_luma]
    lift: vec4<f32>,
    gamma: vec4<f32>,
    gain: vec4<f32>,
    offset: vec4<f32>,

    // 256-entry 1D Tone Curve LUT: [master_y, red, green, blue]
    curve_lut: array<vec4<f32>, 256>,
};

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;
@group(0) @binding(2) var<uniform> u: GradeUniforms;

struct VertexOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOut {
    // Fullscreen triangle covering NDC [-1, 1] with UV [0, 1] top-left to bottom-right
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var uvs = array<vec2<f32>, 3>(
        vec2<f32>(0.0, 1.0),
        vec2<f32>(2.0, 1.0),
        vec2<f32>(0.0, -1.0),
    );
    var out: VertexOut;
    out.pos = vec4<f32>(positions[idx], 0.0, 1.0);
    out.uv = uvs[idx];
    return out;
}

const REC709: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);
const FLAG_BYPASS: u32 = 1u << 0u;
const FLAG_SPLIT: u32 = 1u << 1u;
const FLAG_OUTPUT_LINEAR: u32 = 1u << 2u;
const FLAG_CURVES: u32 = 1u << 3u;

fn linear_to_srgb_ch(c: f32) -> f32 {
    if (c <= 0.0) {
        return 0.0;
    } else if (c <= 0.0031308) {
        return c * 12.92;
    } else {
        return 1.055 * pow(c, 1.0 / 2.4) - 0.055;
    }
}

fn linear_to_srgb(rgb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        linear_to_srgb_ch(rgb.r),
        linear_to_srgb_ch(rgb.g),
        linear_to_srgb_ch(rgb.b),
    );
}

fn srgb_to_linear_ch(c: f32) -> f32 {
    if (c <= 0.04045) {
        return c / 12.92;
    } else {
        return pow((c + 0.055) / 1.055, 2.4);
    }
}

fn srgb_to_linear(rgb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        srgb_to_linear_ch(rgb.r),
        srgb_to_linear_ch(rgb.g),
        srgb_to_linear_ch(rgb.b),
    );
}

fn safe_pow(x: f32, e: f32) -> f32 {
    if (x > 0.0) {
        return pow(x, e);
    }
    return 0.0;
}

fn sample_curve_lut(x: f32, ch: u32) -> f32 {
    let f = clamp(x, 0.0, 1.0) * 255.0;
    let i0 = min(u32(floor(f)), 255u);
    let i1 = min(i0 + 1u, 255u);
    let frac = f - f32(i0);
    let v0 = u.curve_lut[i0];
    let v1 = u.curve_lut[i1];
    if (ch == 0u) {
        return mix(v0.x, v1.x, frac);
    } else if (ch == 1u) {
        return mix(v0.y, v1.y, frac);
    } else if (ch == 2u) {
        return mix(v0.z, v1.z, frac);
    } else {
        return mix(v0.w, v1.w, frac);
    }
}

fn apply_grade(linear_rgb: vec3<f32>) -> vec3<f32> {
    // 1. Exposure in linear light (EV stops)
    let exp_mult = exp2(u.exposure);
    var rgb = max(linear_rgb * exp_mult, vec3<f32>(0.0));

    // 2. White Balance (Temperature & Tint) in linear light, luminance-preserving
    let temp = u.temperature / 100.0;
    let tint = u.tint / 100.0;
    let wb = vec3<f32>(
        exp2(temp * 0.40 + tint * 0.15),
        exp2(-tint * 0.30),
        exp2(-temp * 0.40 + tint * 0.15),
    );
    let wb_luma = dot(wb, REC709);
    rgb = rgb * (wb / wb_luma);

    // 3. Extended perceptual sRGB for intuitive tonal controls
    var p = linear_to_srgb(rgb);

    // 4. Blacks & Whites endpoint shaping
    let luma0 = clamp(dot(p, REC709), 0.0, 1.0);
    let blacks_n = u.blacks / 100.0;
    let whites_n = u.whites / 100.0;
    let w_black = pow(1.0 - luma0, 3.0);
    let w_white = pow(luma0, 3.0);
    let endpoint_delta = blacks_n * 0.18 * w_black + whites_n * 0.22 * w_white;
    p = max(p + vec3<f32>(endpoint_delta), vec3<f32>(0.0));

    // 5. Shadows & Highlights tonal masks
    let luma1 = clamp(dot(p, REC709), 0.0, 1.0);
    let shadows_n = u.shadows / 100.0;
    let highlights_n = u.highlights / 100.0;
    let w_shad = pow(1.0 - luma1, 1.8) * (0.2 + 0.8 * smoothstep(0.0, 0.08, luma1));
    let w_high = pow(luma1, 1.8) * (0.2 + 0.8 * (1.0 - smoothstep(0.92, 1.0, luma1)));
    let tone_shift = shadows_n * 0.35 * w_shad + highlights_n * 0.35 * w_high;
    let scale = clamp(1.0 + tone_shift / max(luma1, 0.05), 0.2, 4.0);
    let blend = smoothstep(0.0, 0.08, luma1);
    p = mix(p + vec3<f32>(tone_shift), p * scale, blend);

    // 6. Contrast pivoted at perceptual mid-gray (0.5)
    let slope = exp2(u.contrast / 100.0);
    p = (p - vec3<f32>(0.5)) * slope + vec3<f32>(0.5);

    // 7. Primaries Color Wheels: Lift -> Gain -> Gamma -> Offset
    let l_amt = u.lift.rgb * 0.25 + vec3<f32>(u.lift.w * 0.25);
    p = p + l_amt * (vec3<f32>(1.0) - p);

    let g_mult = max(vec3<f32>(1.0) + u.gain.rgb * 0.50 + vec3<f32>(u.gain.w * 0.60), vec3<f32>(0.1));
    p = p * g_mult;

    let gam_exp = exp2(-(u.gamma.rgb * 0.55 + vec3<f32>(u.gamma.w * 0.70)));
    p = vec3<f32>(
        safe_pow(p.r, gam_exp.r),
        safe_pow(p.g, gam_exp.g),
        safe_pow(p.b, gam_exp.b),
    );

    let o_amt = u.offset.rgb * 0.25 + vec3<f32>(u.offset.w * 0.30);
    p = p + o_amt;

    // 8. Vibrance & Saturation
    let luma2 = dot(p, REC709);
    let max_c = max(p.r, max(p.g, p.b));
    let min_c = min(p.r, min(p.g, p.b));
    let cur_sat = clamp(max_c - min_c, 0.0, 1.0);
    let vib_amount = (u.vibrance / 100.0) * (1.0 - cur_sat);
    let sat_factor = max(0.0, 1.0 + (u.saturation / 100.0) + vib_amount);
    p = mix(vec3<f32>(luma2), p, sat_factor);

    var out = clamp(p, vec3<f32>(0.0), vec3<f32>(1.0));

    // 9. Custom Tone Curves (Master Y -> per-channel R, G, B via 256-entry LUT)
    if ((u.flags & FLAG_CURVES) != 0u) {
        let mr = sample_curve_lut(out.r, 0u);
        let mg = sample_curve_lut(out.g, 0u);
        let mb = sample_curve_lut(out.b, 0u);
        out = vec3<f32>(
            sample_curve_lut(mr, 1u),
            sample_curve_lut(mg, 2u),
            sample_curve_lut(mb, 3u),
        );
    }

    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let rect_min = u.img_rect.xy;
    let rect_size = max(u.img_rect.zw - u.img_rect.xy, vec2<f32>(1e-5));
    let img_uv = (in.uv - rect_min) / rect_size;

    // Sample unconditionally so textureSample stays in uniform control flow
    let sampled = textureSample(src_tex, src_sampler, clamp(img_uv, vec2<f32>(0.0), vec2<f32>(1.0)));

    if (img_uv.x < 0.0 || img_uv.x > 1.0 || img_uv.y < 0.0 || img_uv.y > 1.0) {
        discard;
    }

    let bypass = (u.flags & FLAG_BYPASS) != 0u;
    let split_enabled = (u.flags & FLAG_SPLIT) != 0u;
    let output_linear = (u.flags & FLAG_OUTPUT_LINEAR) != 0u;

    var show_orig = bypass;
    if (split_enabled && img_uv.x < u.split_x) {
        show_orig = true;
    }

    var out_srgb: vec3<f32>;
    if (show_orig) {
        out_srgb = clamp(linear_to_srgb(max(sampled.rgb, vec3<f32>(0.0))), vec3<f32>(0.0), vec3<f32>(1.0));
    } else {
        out_srgb = apply_grade(sampled.rgb);
    }

    if (output_linear) {
        return vec4<f32>(srgb_to_linear(out_srgb), sampled.a);
    } else {
        return vec4<f32>(out_srgb, sampled.a);
    }
}
