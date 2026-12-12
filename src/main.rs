#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod gpu;
mod grading;
mod media;
mod ui;

use std::path::{Path, PathBuf};
use std::time::Instant;

use app::KromabayApp;
use gpu::HeadlessGpuGrader;
use grading::{GradeParams, GradePreset, apply_grade_cpu};
use media::{load_image, save_rgba8_image};

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/icons/kromabay_256.png");

fn main() -> eframe::Result {
    env_logger::init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("batch") {
        if let Err(err) = run_batch_cli(&args[1..]) {
            eprintln!("Error: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }

    let initial_file: Option<PathBuf> = std::env::args_os().nth(1).map(PathBuf::from);

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Kromabay")
        .with_app_id("kromabay")
        .with_inner_size([1360.0, 840.0])
        .with_min_inner_size([900.0, 580.0])
        .with_drag_and_drop(true);

    if let Ok(icon) = eframe::icon_data::from_png_bytes(APP_ICON_PNG) {
        viewport = viewport.with_icon(icon);
    }

    let native_options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    eframe::run_native(
        "Kromabay",
        native_options,
        Box::new(move |cc| {
            let mut app = KromabayApp::new(cc);
            if let Some(path) = initial_file {
                app.start_import_path(path, &cc.egui_ctx);
            }
            Ok(Box::new(app))
        }),
    )
}

fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "tif" | "tiff" | "webp" | "bmp"
            )
        })
        .unwrap_or(false)
}

fn load_preset_params(spec: &str) -> Result<(String, GradeParams), String> {
    let p = Path::new(spec);
    if p.is_file() {
        let raw = std::fs::read_to_string(p)
            .map_err(|e| format!("Gagal membaca file preset '{}': {e}", p.display()))?;
        if let Ok(preset) = serde_json::from_str::<GradePreset>(&raw) {
            return Ok((preset.name, preset.params));
        }
        if let Ok(params) = serde_json::from_str::<GradeParams>(&raw) {
            let name = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Custom")
                .to_string();
            return Ok((name, params));
        }
        return Err(format!("Format JSON preset '{}' tidak valid", p.display()));
    }

    let needle = spec.to_ascii_lowercase();
    for (name, params) in GradeParams::built_in_presets() {
        if name.to_ascii_lowercase() == needle {
            return Ok((name.to_string(), params));
        }
    }
    Err(format!(
        "Preset '{spec}' tidak ditemukan (berikan path .json atau nama preset bawaan)"
    ))
}

fn run_batch_cli(args: &[String]) -> Result<(), String> {
    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut preset_spec: Option<String> = None;
    let mut format = "jpg".to_string();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                println!(
                    "Usage: kromabay batch --input <file|dir> --output <dir> --preset <preset.json|name> [--format jpg|png]"
                );
                return Ok(());
            }
            "-i" | "--input" => {
                i += 1;
                input = args.get(i).map(PathBuf::from);
            }
            "-o" | "--output" => {
                i += 1;
                output = args.get(i).map(PathBuf::from);
            }
            "-p" | "--preset" => {
                i += 1;
                preset_spec = args.get(i).cloned();
            }
            "-f" | "--format" => {
                i += 1;
                if let Some(f) = args.get(i) {
                    format = f.to_ascii_lowercase();
                }
            }
            other => return Err(format!("Argumen tidak dikenal: {other}")),
        }
        i += 1;
    }

    let input = input.ok_or("Argumen --input wajib diisi")?;
    let output = output.ok_or("Argumen --output wajib diisi")?;
    let preset_spec = preset_spec.ok_or("Argumen --preset wajib diisi")?;
    let (preset_name, params) = load_preset_params(&preset_spec)?;

    let mut files: Vec<PathBuf> = Vec::new();
    if input.is_file() {
        files.push(input);
    } else if input.is_dir() {
        for entry in std::fs::read_dir(&input)
            .map_err(|e| format!("Gagal membaca folder '{}': {e}", input.display()))?
        {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_file() && is_supported_image(&path) {
                files.push(path);
            }
        }
        files.sort();
    } else {
        return Err(format!("Input '{}' tidak ditemukan", input.display()));
    }

    if files.is_empty() {
        return Err("Tidak ada file gambar yang ditemukan di input".to_string());
    }

    std::fs::create_dir_all(&output)
        .map_err(|e| format!("Gagal membuat folder output '{}': {e}", output.display()))?;

    let mut gpu = HeadlessGpuGrader::new().ok();
    if let Some(ref g) = gpu {
        println!(
            "Kromabay Batch GPU [{}] | Preset: {} | {} file",
            g.adapter_name,
            preset_name,
            files.len()
        );
    } else {
        println!(
            "Kromabay Batch CPU fallback | Preset: {} | {} file",
            preset_name,
            files.len()
        );
    }

    let total_t0 = Instant::now();
    for (idx, path) in files.iter().enumerate() {
        let t0 = Instant::now();
        let frame = load_image(path)?;
        let rgba8 = if let Some(ref mut g) = gpu {
            g.grade_frame_rgba8(&frame, &params)?
        } else {
            let mut out = vec![0u8; (frame.width * frame.height * 4) as usize];
            for px in 0..(frame.width * frame.height) as usize {
                let lin = [
                    frame.linear_rgba_f16[px * 4].to_f32(),
                    frame.linear_rgba_f16[px * 4 + 1].to_f32(),
                    frame.linear_rgba_f16[px * 4 + 2].to_f32(),
                ];
                let graded = apply_grade_cpu(lin, &params);
                out[px * 4] = (graded[0] * 255.0).round().clamp(0.0, 255.0) as u8;
                out[px * 4 + 1] = (graded[1] * 255.0).round().clamp(0.0, 255.0) as u8;
                out[px * 4 + 2] = (graded[2] * 255.0).round().clamp(0.0, 255.0) as u8;
                out[px * 4 + 3] = 255;
            }
            out
        };

        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("graded");
        let out_path = output.join(format!("{stem}.{format}"));
        save_rgba8_image(&out_path, frame.width, frame.height, rgba8)?;
        println!(
            "  [{:02}/{:02}] {} ({}x{}) -> {} ({:.2}s)",
            idx + 1,
            files.len(),
            frame.source_name,
            frame.width,
            frame.height,
            out_path.display(),
            t0.elapsed().as_secs_f32()
        );
    }

    println!(
        "Selesai: {} foto diekspor ke {} dalam {:.2}s",
        files.len(),
        output.display(),
        total_t0.elapsed().as_secs_f32()
    );
    Ok(())
}
