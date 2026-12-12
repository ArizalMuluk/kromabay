use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::egui_wgpu;
use egui::{
    Color32, CornerRadius, FontId, Key, Margin, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind,
    Ui, Vec2,
};

use crate::gpu::{GpuExportJob, ViewportPaintCallback, init_gpu_resources};
use crate::grading::{
    ColorWheel, CurveChannel, CurveChannelId, GradeParams, GradePreset, HistogramData,
    LayerVisibility, ParadeData, ToneCurves, VectorscopeData, apply_grade_cpu, compute_scopes,
    dot_luma, linear_to_srgb_channel_unclamped,
};
use crate::media::{
    Frame, MediaKind, MediaSource, StillImageSource, generate_sample_frame, load_image,
    save_rgba8_image,
};
use crate::ui::{
    DR_AMBER, DR_BG_CARD, DR_BG_HEADER, DR_BG_HOVER, DR_BG_PANEL, DR_BG_VIEWER, DR_BG_WELL,
    DR_BORDER_DARK, DR_BORDER_SUBTLE, DR_RED, DR_STATUS_ERR, DR_STATUS_OK, DR_TEXT, DR_TEXT_MUTED,
    DR_TEXT_SECONDARY, GradeNode, SliderCue, SliderResult, ToolButtonTone, UiIcon,
    apply_resolve_theme, dr_icon_button, dr_slider, dr_tab_strip, dr_tool_button,
    draw_color_wheel, draw_dr_histogram, draw_dr_node_graph, draw_dr_parade, draw_dr_vectorscope,
    draw_split_overlay, draw_still_card, draw_tone_curve_editor, draw_viewer_frame, paint_icon,
    paint_top_highlight,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatusKind {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConsoleTab {
    Primaries,
    ColorWheels,
    Curves,
    History,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScopeTab {
    Parade,
    Vectorscope,
    Histogram,
    ClipInfo,
}

#[derive(Debug, Clone, Copy)]
struct SampledPixel {
    x: u32,
    y: u32,
    srgb: [u8; 3],
    luma_pct: f32,
}

struct LoadedFramePayload {
    frame: Frame,
    grid_w: usize,
    grid_h: usize,
    grid: Vec<[f32; 3]>,
}

enum BgEvent {
    ImportFinished(Result<LoadedFramePayload, String>),
    ExportFinished(Result<PathBuf, String>),
}

pub struct KromabayApp {
    media: Box<dyn MediaSource>,
    params: GradeParams,
    node_vis: LayerVisibility,
    selected_node: GradeNode,

    // User-grabbed Stills in the Gallery panel (session stills + built-in looks)
    user_stills: Vec<(String, GradeParams)>,

    // Interactive History timeline
    history: Vec<(String, GradeParams)>,
    history_index: usize,
    drag_snapshot: Option<GradeParams>,

    // Downsampled 96x64 linear grid + cached live Parade & Histogram scopes
    scope_grid_frame_id: u64,
    scope_grid_w: usize,
    scope_grid_h: usize,
    scope_grid: Vec<[f32; 3]>,
    scope_cache_key: Option<(u64, GradeParams, bool)>,
    histogram: HistogramData,
    parade: ParadeData,
    vectorscope: VectorscopeData,
    active_curve_ch: CurveChannelId,
    curve_drag_pt: Option<usize>,

    // Background worker channel for non-blocking import & GPU export
    bg_tx: Sender<BgEvent>,
    bg_rx: Receiver<BgEvent>,
    import_in_progress: bool,
    export_in_progress: bool,

    // Viewer state
    zoom: f32,
    pan: Vec2,
    fit_to_view: bool,
    bypass_toggle: bool,
    split_view: bool,
    split_x: f32,
    pixel_probe_active: bool,
    sampled_pixel: Option<SampledPixel>,

    // DaVinci Resolve Color Page layout toggles
    show_gallery: bool,
    show_nodes: bool,
    show_scopes: bool,
    console_tab: ConsoleTab,
    scope_tab: ScopeTab,

    // Help dialogs
    show_shortcuts_modal: bool,
    show_about_modal: bool,

    gpu_info: String,
    status: (String, StatusKind),
}

impl KromabayApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_resolve_theme(&cc.egui_ctx);

        let gpu_info = if let Some(render_state) = cc.wgpu_render_state.as_ref() {
            init_gpu_resources(render_state);
            let info = render_state.adapter.get_info();
            format!("{:?} · {}", info.backend, info.name)
        } else {
            "WGPU tidak tersedia".to_string()
        };

        let sample = generate_sample_frame();
        let scope_grid_frame_id = sample.id;
        let (scope_grid_w, scope_grid_h, scope_grid) = sample.downsample_grid_linear_rgb(96, 64);
        let media: Box<dyn MediaSource> = Box::new(StillImageSource::new(sample));

        let initial_params = GradeParams::neutral();
        let (histogram, parade, vectorscope) =
            compute_scopes(scope_grid_w, scope_grid_h, &scope_grid, &initial_params, false);
        let (bg_tx, bg_rx) = mpsc::channel();

        Self {
            media,
            params: initial_params,
            node_vis: LayerVisibility::default(),
            selected_node: GradeNode::ToneLight,
            user_stills: Vec::new(),
            history: vec![("Initial clip".to_string(), initial_params)],
            history_index: 0,
            drag_snapshot: None,
            scope_grid_frame_id,
            scope_grid_w,
            scope_grid_h,
            scope_grid,
            scope_cache_key: Some((scope_grid_frame_id, initial_params, false)),
            histogram,
            parade,
            vectorscope,
            active_curve_ch: CurveChannelId::Master,
            curve_drag_pt: None,
            bg_tx,
            bg_rx,
            import_in_progress: false,
            export_in_progress: false,
            zoom: 1.0,
            pan: Vec2::ZERO,
            fit_to_view: true,
            bypass_toggle: false,
            split_view: false,
            split_x: 0.5,
            pixel_probe_active: false,
            sampled_pixel: None,
            show_gallery: true,
            show_nodes: true,
            show_scopes: true,
            console_tab: ConsoleTab::Primaries,
            scope_tab: ScopeTab::Parade,
            show_shortcuts_modal: false,
            show_about_modal: false,
            gpu_info,
            status: (
                "Buka gambar (Ctrl+O) atau seret file ke Viewer".to_string(),
                StatusKind::Info,
            ),
        }
    }

    fn effective_params(&self) -> GradeParams {
        self.params.with_visibility(self.node_vis)
    }

    fn set_status(&mut self, msg: impl Into<String>, kind: StatusKind) {
        self.status = (msg.into(), kind);
    }

    fn poll_background_events(&mut self) {
        while let Ok(ev) = self.bg_rx.try_recv() {
            match ev {
                BgEvent::ImportFinished(res) => {
                    self.import_in_progress = false;
                    match res {
                        Ok(payload) => {
                            let msg = format!(
                                "Media dimuat: {} ({}×{}, {}-bit)",
                                payload.frame.source_name,
                                payload.frame.width,
                                payload.frame.height,
                                payload.frame.source_bit_depth
                            );
                            self.scope_grid_frame_id = payload.frame.id;
                            self.scope_grid_w = payload.grid_w;
                            self.scope_grid_h = payload.grid_h;
                            self.scope_grid = payload.grid;
                            self.scope_cache_key = None;
                            self.media = Box::new(StillImageSource::new(payload.frame));
                            self.fit_to_view = true;
                            self.pan = Vec2::ZERO;
                            self.sampled_pixel = None;
                            self.set_status(msg, StatusKind::Success);
                        }
                        Err(err) => {
                            self.set_status(err, StatusKind::Error);
                        }
                    }
                }
                BgEvent::ExportFinished(res) => {
                    self.export_in_progress = false;
                    match res {
                        Ok(path) => self.set_status(
                            format!("Export selesai: {}", path.display()),
                            StatusKind::Success,
                        ),
                        Err(err) => self.set_status(err, StatusKind::Error),
                    }
                }
            }
        }
    }

    fn commit_history(&mut self, label: impl Into<String>, next: GradeParams) {
        if self.history.get(self.history_index).map(|(_, p)| *p) == Some(next) {
            return;
        }
        self.history.truncate(self.history_index + 1);
        self.history.push((label.into(), next));
        if self.history.len() > 100 {
            self.history.remove(0);
        }
        self.history_index = self.history.len() - 1;
    }

    fn apply_params_with_history(&mut self, label: impl Into<String>, next: GradeParams) {
        if self.params != next {
            self.params = next;
            self.commit_history(label, next);
        }
    }

    fn can_undo(&self) -> bool {
        self.history_index > 0
    }

    fn can_redo(&self) -> bool {
        self.history_index + 1 < self.history.len()
    }

    fn undo(&mut self) {
        if self.can_undo() {
            self.history_index -= 1;
            self.params = self.history[self.history_index].1;
            let name = self.history[self.history_index].0.clone();
            self.set_status(format!("Undo · {name}"), StatusKind::Info);
        }
    }

    fn redo(&mut self) {
        if self.can_redo() {
            self.history_index += 1;
            self.params = self.history[self.history_index].1;
            let name = self.history[self.history_index].0.clone();
            self.set_status(format!("Redo · {name}"), StatusKind::Info);
        }
    }

    fn jump_history(&mut self, idx: usize) {
        if idx < self.history.len() {
            self.history_index = idx;
            self.params = self.history[idx].1;
        }
    }

    fn grab_still(&mut self) {
        let num = self.user_stills.len() + 1;
        let name = format!("Still {num:02}");
        self.user_stills.push((name.clone(), self.effective_params()));
        self.show_gallery = true;
        self.set_status(format!("{name} disimpan ke Gallery"), StatusKind::Success);
    }

    fn toggle_selected_node_bypass(&mut self) {
        match self.selected_node {
            GradeNode::WhiteBalance => self.node_vis.white_balance = !self.node_vis.white_balance,
            GradeNode::ToneLight => self.node_vis.tone_light = !self.node_vis.tone_light,
            GradeNode::ColorWheels => self.node_vis.color_wheels = !self.node_vis.color_wheels,
            GradeNode::ColorPresence => {
                self.node_vis.color_presence = !self.node_vis.color_presence
            }
            GradeNode::ToneCurves => self.node_vis.curves = !self.node_vis.curves,
        }
    }

    fn refresh_scopes_if_needed(&mut self, frame: &Frame, effective: GradeParams, bypass: bool) {
        if self.scope_grid_frame_id != frame.id {
            self.scope_grid_frame_id = frame.id;
            let (w, h, grid) = frame.downsample_grid_linear_rgb(96, 64);
            self.scope_grid_w = w;
            self.scope_grid_h = h;
            self.scope_grid = grid;
            self.scope_cache_key = None;
        }
        let key = (frame.id, effective, bypass);
        if self.scope_cache_key != Some(key) {
            let (hist, parade, vscope) = compute_scopes(
                self.scope_grid_w,
                self.scope_grid_h,
                &self.scope_grid,
                &effective,
                bypass,
            );
            self.histogram = hist;
            self.parade = parade;
            self.vectorscope = vscope;
            self.scope_cache_key = Some(key);
        }
    }

    /// Decode an image and build its scope grid on a background thread so UI FPS never drops.
    pub fn start_import_path(&mut self, path: PathBuf, ctx: &egui::Context) {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("gambar")
            .to_string();
        self.import_in_progress = true;
        self.set_status(format!("Mengimpor {name}..."), StatusKind::Info);

        let tx = self.bg_tx.clone();
        let ctx_clone = ctx.clone();
        std::thread::spawn(move || {
            let res = load_image(&path).map(|frame| {
                let (grid_w, grid_h, grid) = frame.downsample_grid_linear_rgb(96, 64);
                LoadedFramePayload {
                    frame,
                    grid_w,
                    grid_h,
                    grid,
                }
            });
            let _ = tx.send(BgEvent::ImportFinished(res));
            ctx_clone.request_repaint();
        });
    }

    fn open_image_dialog(&mut self, ctx: &egui::Context) {
        let file = rfd::FileDialog::new()
            .set_title("Import Media")
            .add_filter(
                "Images (PNG, JPEG, TIFF, WebP, BMP)",
                &["png", "jpg", "jpeg", "tif", "tiff", "webp", "bmp"],
            )
            .pick_file();

        if let Some(path) = file {
            self.start_import_path(path, ctx);
        }
    }

    fn load_sample_image(&mut self) {
        let sample = generate_sample_frame();
        let (w, h, grid) = sample.downsample_grid_linear_rgb(96, 64);
        self.scope_grid_frame_id = sample.id;
        self.scope_grid_w = w;
        self.scope_grid_h = h;
        self.scope_grid = grid;
        self.scope_cache_key = None;
        self.media = Box::new(StillImageSource::new(sample));
        self.fit_to_view = true;
        self.pan = Vec2::ZERO;
        self.sampled_pixel = None;
        self.set_status("Reference chart dimuat", StatusKind::Info);
    }

    fn export_image_dialog(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.export_in_progress {
            return;
        }

        let Some(render_state) = frame.wgpu_render_state() else {
            self.set_status(
                "Export gagal: wgpu render state tidak tersedia",
                StatusKind::Error,
            );
            return;
        };

        let cur = self.media.current_frame();
        let default_name = cur
            .source_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .map(|stem| format!("{stem}_graded.png"))
            .unwrap_or_else(|| "kromabay_graded.png".to_string());

        let Some(path) = rfd::FileDialog::new()
            .set_title("Export Graded Image")
            .set_file_name(&default_name)
            .add_filter("PNG (Lossless)", &["png"])
            .add_filter("JPEG (Quality 95%)", &["jpg", "jpeg"])
            .add_filter("TIFF (Lossless)", &["tif", "tiff"])
            .add_filter("WebP", &["webp"])
            .add_filter("BMP", &["bmp"])
            .save_file()
        else {
            return;
        };

        let job = match GpuExportJob::prepare(render_state, &cur) {
            Ok(j) => j,
            Err(e) => {
                self.set_status(e, StatusKind::Error);
                return;
            }
        };

        let effective = self.effective_params();
        let out_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("gambar")
            .to_string();
        self.export_in_progress = true;
        self.set_status(format!("Mengekspor {out_name}..."), StatusKind::Info);

        let tx = self.bg_tx.clone();
        let ctx_clone = ctx.clone();
        std::thread::spawn(move || {
            let res = job
                .render_rgba8(&effective)
                .and_then(|rgba| save_rgba8_image(&path, job.width, job.height, rgba))
                .map(|()| path);
            let _ = tx.send(BgEvent::ExportFinished(res));
            ctx_clone.request_repaint();
        });
    }

    fn save_preset_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Export Look (.json)")
            .set_file_name("kromabay_look.json")
            .add_filter("Kromabay Look (*.json)", &["json"])
            .save_file()
        else {
            return;
        };

        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Custom look")
            .to_string();
        let preset = GradePreset::new(name, self.effective_params());

        match serde_json::to_string_pretty(&preset)
            .map_err(|e| format!("Gagal serialize look: {e}"))
            .and_then(|json| {
                std::fs::write(&path, json).map_err(|e| format!("Gagal menulis file look: {e}"))
            }) {
            Ok(()) => self.set_status(
                format!("Look diekspor ke {}", path.display()),
                StatusKind::Success,
            ),
            Err(e) => self.set_status(e, StatusKind::Error),
        }
    }

    fn load_preset_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Import Look (.json)")
            .add_filter("Kromabay Look (*.json)", &["json"])
            .pick_file()
        else {
            return;
        };

        match std::fs::read_to_string(&path)
            .map_err(|e| format!("Gagal membaca file look: {e}"))
            .and_then(|text| {
                serde_json::from_str::<GradePreset>(&text)
                    .map_err(|e| format!("Format look JSON tidak valid: {e}"))
            }) {
            Ok(preset) => {
                self.apply_params_with_history(format!("Look: {}", preset.name), preset.params);
                self.set_status(
                    format!("Look '{}' diterapkan", preset.name),
                    StatusKind::Success,
                );
            }
            Err(e) => self.set_status(e, StatusKind::Error),
        }
    }

    fn reset_workspace(&mut self) {
        self.show_gallery = true;
        self.show_nodes = true;
        self.show_scopes = true;
        self.console_tab = ConsoleTab::Primaries;
        self.scope_tab = ScopeTab::Parade;
        self.fit_to_view = true;
        self.pan = Vec2::ZERO;
    }

    fn handle_shortcuts_and_drops(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let dropped_paths: Vec<_> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if let Some(first_path) = dropped_paths.into_iter().next() {
            if first_path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            {
                if let Ok(text) = std::fs::read_to_string(&first_path)
                    && let Ok(preset) = serde_json::from_str::<GradePreset>(&text)
                {
                    self.apply_params_with_history(
                        format!("Look: {}", preset.name),
                        preset.params,
                    );
                    self.set_status(
                        format!("Look '{}' diterapkan", preset.name),
                        StatusKind::Success,
                    );
                }
            } else {
                self.start_import_path(first_path, ctx);
            }
        }

        if ctx.egui_wants_keyboard_input() {
            return;
        }

        let (
            open,
            export,
            undo,
            redo,
            toggle_node,
            grab_still,
            fit,
            actual,
            toggle_wipe,
            bypass_toggle,
        ) = ctx.input_mut(|i| {
            let open = i.consume_key(Modifiers::COMMAND, Key::O);
            let export = i.consume_key(Modifiers::COMMAND, Key::S);
            let redo = i.consume_key(Modifiers::COMMAND, Key::Y)
                || i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
            let undo = i.consume_key(Modifiers::COMMAND, Key::Z);
            let toggle_node = i.consume_key(Modifiers::COMMAND, Key::D);
            let bypass_toggle = i.consume_key(Modifiers::SHIFT, Key::D);
            let grab_still = i.consume_key(Modifiers::COMMAND, Key::G);
            let fit = i.consume_key(Modifiers::NONE, Key::Num0)
                || i.consume_key(Modifiers::SHIFT, Key::Z);
            let actual = i.consume_key(Modifiers::NONE, Key::Num1);
            let toggle_wipe = i.consume_key(Modifiers::COMMAND, Key::W);
            (
                open,
                export,
                undo,
                redo,
                toggle_node,
                grab_still,
                fit,
                actual,
                toggle_wipe,
                bypass_toggle,
            )
        });

        if open {
            self.open_image_dialog(ctx);
        }
        if export {
            self.export_image_dialog(ctx, frame);
        }
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
        if toggle_node {
            self.toggle_selected_node_bypass();
        }
        if bypass_toggle {
            self.bypass_toggle = !self.bypass_toggle;
        }
        if grab_still {
            self.grab_still();
        }
        if fit {
            self.fit_to_view = true;
            self.pan = Vec2::ZERO;
        }
        if actual {
            self.fit_to_view = false;
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
        }
        if toggle_wipe {
            self.split_view = !self.split_view;
        }
    }

    /// Top Header Bar: calm wordmark, structured menus, workspace toggles, undo/redo, primary Export.
    fn show_top_bar(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::Panel::top("dr_top_bar")
            .frame(
                egui::Frame::NONE
                    .fill(DR_BG_HEADER)
                    .stroke(Stroke::new(1.0, DR_BORDER_DARK))
                    .inner_margin(Margin::symmetric(12, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    egui::MenuBar::new().ui(ui, |ui| {
                        let (dot_r, _) =
                            ui.allocate_exact_size(Vec2::new(8.0, 16.0), Sense::hover());
                        ui.painter().circle_filled(dot_r.center(), 3.0, DR_AMBER);
                        ui.label(
                            egui::RichText::new("Kromabay")
                                .strong()
                                .size(13.0)
                                .color(DR_TEXT),
                        );
                        ui.add_space(8.0);

                        ui.menu_button("File", |ui| {
                            if menu_action(ui, "Import media...", "Ctrl+O", true) {
                                self.open_image_dialog(&ctx);
                                ui.close();
                            }
                            if menu_action(ui, "Load reference chart", "", true) {
                                self.load_sample_image();
                                ui.close();
                            }
                            ui.separator();
                            if menu_action(
                                ui,
                                "Export graded image...",
                                "Ctrl+S",
                                !self.export_in_progress,
                            ) {
                                self.export_image_dialog(&ctx, frame);
                                ui.close();
                            }
                            ui.separator();
                            if menu_action(ui, "Import look (.json)...", "", true) {
                                self.load_preset_dialog();
                                ui.close();
                            }
                            if menu_action(ui, "Export look (.json)...", "", true) {
                                self.save_preset_dialog();
                                ui.close();
                            }
                            ui.separator();
                            if menu_action(ui, "Quit Kromabay", "", true) {
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        });

                        ui.menu_button("Edit", |ui| {
                            if menu_action(ui, "Undo", "Ctrl+Z", self.can_undo()) {
                                self.undo();
                                ui.close();
                            }
                            if menu_action(ui, "Redo", "Ctrl+Y", self.can_redo()) {
                                self.redo();
                                ui.close();
                            }
                        });

                        ui.menu_button("Color", |ui| {
                            if menu_action(ui, "Grab still to Gallery", "Ctrl+G", true) {
                                self.grab_still();
                                ui.close();
                            }
                            if menu_action(ui, "Bypass selected node", "Ctrl+D", true) {
                                self.toggle_selected_node_bypass();
                                ui.close();
                            }
                            menu_toggle(ui, &mut self.bypass_toggle, "Bypass all grades", "Shift+D");
                            menu_toggle(ui, &mut self.split_view, "Image wipe", "Ctrl+W");
                            ui.separator();
                            if menu_action(ui, "Reset all grades", "", true) {
                                self.apply_params_with_history(
                                    "Reset all grades",
                                    GradeParams::neutral(),
                                );
                                self.node_vis = LayerVisibility::default();
                                self.set_status("Semua node dan grade direset", StatusKind::Info);
                                ui.close();
                            }
                        });

                        ui.menu_button("Workspace", |ui| {
                            menu_toggle(ui, &mut self.show_gallery, "Gallery", "");
                            menu_toggle(ui, &mut self.show_nodes, "Nodes", "");
                            menu_toggle(ui, &mut self.show_scopes, "Scopes", "");
                            ui.separator();
                            if menu_action(ui, "Reset layout", "", true) {
                                self.reset_workspace();
                                ui.close();
                            }
                        });

                        ui.menu_button("Help", |ui| {
                            if menu_action(ui, "Keyboard shortcuts", "", true) {
                                self.show_shortcuts_modal = true;
                                ui.close();
                            }
                            if menu_action(ui, "About Kromabay", "", true) {
                                self.show_about_modal = true;
                                ui.close();
                            }
                        });
                    });

                    ui.separator();

                    resolve_toggle_pill(ui, &mut self.show_gallery, "Gallery");
                    resolve_toggle_pill(ui, &mut self.show_nodes, "Nodes");
                    resolve_toggle_pill(ui, &mut self.show_scopes, "Scopes");

                    ui.separator();

                    if dr_icon_button(ui, UiIcon::Undo, self.can_undo())
                        .on_hover_text("Undo (Ctrl+Z)")
                        .clicked()
                    {
                        self.undo();
                    }
                    if dr_icon_button(ui, UiIcon::Redo, self.can_redo())
                        .on_hover_text("Redo (Ctrl+Y)")
                        .clicked()
                    {
                        self.redo();
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if dr_tool_button(
                            ui,
                            UiIcon::Export,
                            if self.export_in_progress {
                                "Exporting..."
                            } else {
                                "Export"
                            },
                            ToolButtonTone::Accent,
                            !self.export_in_progress,
                        )
                        .on_hover_text("Render & export resolusi penuh via GPU (Ctrl+S)")
                        .clicked()
                        {
                            self.export_image_dialog(&ctx, frame);
                        }

                        let cur = self.media.current_frame();
                        ui.label(
                            egui::RichText::new(&cur.source_name)
                                .size(11.5)
                                .color(DR_TEXT_MUTED),
                        );
                    });
                });
            });
    }

    /// Bottom Page Switcher Dock (`Media` | `Color` | `Deliver`) with uniform vector icons.
    fn show_page_dock(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::Panel::bottom("dr_page_dock")
            .frame(
                egui::Frame::NONE
                    .fill(DR_BG_HEADER)
                    .stroke(Stroke::new(1.0, DR_BORDER_DARK))
                    .inner_margin(Margin::symmetric(12, 4)),
            )
            .show(ui, |ui| {
                ui.columns(3, |cols| {
                    cols[0].horizontal(|ui| {
                        if self.import_in_progress || self.export_in_progress {
                            ui.add(egui::Spinner::new().size(12.0).color(DR_AMBER));
                        }
                        let col = match self.status.1 {
                            StatusKind::Info => DR_TEXT_MUTED,
                            StatusKind::Success => DR_STATUS_OK,
                            StatusKind::Error => DR_STATUS_ERR,
                        };
                        ui.label(egui::RichText::new(&self.status.0).size(11.0).color(col));
                    });

                    cols[1].horizontal(|ui| {
                        ui.with_layout(
                            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 12.0;
                                    if resolve_page_tab(ui, UiIcon::Folder, "Media", false)
                                        .on_hover_text("Import media (Ctrl+O)")
                                        .clicked()
                                    {
                                        self.open_image_dialog(&ctx);
                                    }
                                    let _ = resolve_page_tab(ui, UiIcon::Sliders, "Color", true)
                                        .on_hover_text("Halaman Color Grading aktif");
                                    if resolve_page_tab(ui, UiIcon::Export, "Deliver", false)
                                        .on_hover_text("Render & export hasil grading (Ctrl+S)")
                                        .clicked()
                                        && !self.export_in_progress
                                    {
                                        self.export_image_dialog(&ctx, frame);
                                    }
                                });
                            },
                        );
                    });

                    cols[2].with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(&self.gpu_info)
                                .size(11.0)
                                .color(DR_TEXT_MUTED),
                        );
                    });
                });
            });
    }

    /// Lower Full-Width Color Grading Console + Bottom-Right Live Scopes.
    fn show_lower_console(&mut self, ui: &mut Ui) {
        egui::Panel::bottom("dr_lower_console")
            .default_size(296.0)
            .size_range(220.0..=384.0)
            .frame(
                egui::Frame::NONE
                    .fill(DR_BG_PANEL)
                    .stroke(Stroke::new(1.0, DR_BORDER_DARK))
                    .inner_margin(Margin::ZERO),
            )
            .show(ui, |ui| {
                if self.show_scopes {
                    egui::Panel::right("dr_scopes_dock")
                        .default_size(352.0)
                        .size_range(256.0..=512.0)
                        .frame(
                            egui::Frame::NONE
                                .fill(DR_BG_PANEL)
                                .stroke(Stroke::new(1.0, DR_BORDER_DARK))
                                .inner_margin(Margin::same(8)),
                        )
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                dr_tab_strip(
                                    ui,
                                    &[
                                        ("Parade", ScopeTab::Parade),
                                        ("Vector", ScopeTab::Vectorscope),
                                        ("Histogram", ScopeTab::Histogram),
                                        ("Clip info", ScopeTab::ClipInfo),
                                    ],
                                    &mut self.scope_tab,
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new("Scopes")
                                                .size(11.0)
                                                .color(DR_TEXT_MUTED),
                                        );
                                    },
                                );
                            });
                            ui.add_space(8.0);

                            match self.scope_tab {
                                ScopeTab::Parade => {
                                    draw_dr_parade(ui, &self.parade);
                                }
                                ScopeTab::Vectorscope => {
                                    draw_dr_vectorscope(ui, &self.vectorscope);
                                }
                                ScopeTab::Histogram => {
                                    draw_dr_histogram(ui, &self.histogram);
                                }
                                ScopeTab::ClipInfo => {
                                    let f = self.media.current_frame();
                                    egui::Frame::NONE
                                        .fill(DR_BG_WELL)
                                        .stroke(Stroke::new(1.0, DR_BORDER_SUBTLE))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(Margin::same(12))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            egui::Grid::new("dr_clip_info")
                                                .num_columns(2)
                                                .spacing([16.0, 6.0])
                                                .show(ui, |ui| {
                                                    let kind = match self.media.kind() {
                                                        MediaKind::StillImage => "Still frame",
                                                        MediaKind::Video { .. } => "Video clip",
                                                    };
                                                    info_row(ui, "Clip", &f.source_name, false);
                                                    info_row(ui, "Type", kind, false);
                                                    info_row(
                                                        ui,
                                                        "Resolution",
                                                        &format!(
                                                            "{} × {} ({:.1} MP)",
                                                            f.width,
                                                            f.height,
                                                            f.megapixels()
                                                        ),
                                                        true,
                                                    );
                                                    info_row(
                                                        ui,
                                                        "Pipeline",
                                                        &format!(
                                                            "{}-bit in → 16-bit linear GPU",
                                                            f.source_bit_depth
                                                        ),
                                                        true,
                                                    );
                                                    if let Some(sp) = self.sampled_pixel {
                                                        info_row(
                                                            ui,
                                                            "Pixel probe",
                                                            &format!(
                                                                "R:{} G:{} B:{} ({:.0}% luma)",
                                                                sp.srgb[0],
                                                                sp.srgb[1],
                                                                sp.srgb[2],
                                                                sp.luma_pct
                                                            ),
                                                            true,
                                                        );
                                                    }
                                                });
                                        });
                                }
                            }
                        });
                }

                egui::CentralPanel::no_frame()
                    .frame(
                        egui::Frame::NONE
                            .fill(DR_BG_PANEL)
                            .inner_margin(Margin::same(8)),
                    )
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            dr_tab_strip(
                                ui,
                                &[
                                    ("Primaries", ConsoleTab::Primaries),
                                    ("Color wheels", ConsoleTab::ColorWheels),
                                    ("Curves", ConsoleTab::Curves),
                                    ("Grade history", ConsoleTab::History),
                                ],
                                &mut self.console_tab,
                            );

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let can_reset = !self.params.is_neutral();
                                    if dr_tool_button(
                                        ui,
                                        UiIcon::Reset,
                                        "Reset grade",
                                        ToolButtonTone::Neutral,
                                        can_reset,
                                    )
                                    .on_hover_text("Reset semua parameter ke netral")
                                    .clicked()
                                    {
                                        self.apply_params_with_history(
                                            "Reset grade",
                                            GradeParams::neutral(),
                                        );
                                        self.node_vis = LayerVisibility::default();
                                        self.set_status(
                                            "Grade direset ke netral",
                                            StatusKind::Info,
                                        );
                                    }

                                    if dr_tool_button(
                                        ui,
                                        UiIcon::Camera,
                                        "Grab still",
                                        ToolButtonTone::Neutral,
                                        true,
                                    )
                                    .on_hover_text("Simpan look saat ini ke Gallery (Ctrl+G)")
                                    .clicked()
                                    {
                                        self.grab_still();
                                    }
                                },
                            );
                        });
                        ui.add_space(8.0);

                        match self.console_tab {
                            ConsoleTab::Primaries => self.show_primaries_deck(ui),
                            ConsoleTab::ColorWheels => self.show_color_wheels_deck(ui),
                            ConsoleTab::Curves => self.show_curves_deck(ui),
                            ConsoleTab::History => self.show_history_deck(ui),
                        }
                    });
            });
    }

    /// 3-Bay horizontal Primaries Deck (all 10 Basic Adjustments visible side-by-side).
    fn show_primaries_deck(&mut self, ui: &mut Ui) {
        let before = self.params;
        let mut agg = SliderResult::default();
        let mut changed_label: Option<&'static str> = None;

        egui::ScrollArea::vertical()
            .id_salt("dr_primaries_scroll")
            .show(ui, |ui| {
                ui.columns(3, |cols| {
                    let wb_sel = self.selected_node == GradeNode::WhiteBalance;
                    console_bay(
                        &mut cols[0],
                        "01",
                        "White balance & primary",
                        self.node_vis.white_balance,
                        wb_sel,
                        |ui| {
                            let r = dr_slider(
                                ui,
                                "Temp",
                                &mut self.params.temperature,
                                -100.0..=100.0,
                                0.0,
                                "",
                                0,
                                0.5,
                                SliderCue::Gradient(
                                    Color32::from_rgb(76, 134, 214),
                                    Color32::from_rgb(228, 168, 76),
                                ),
                            );
                            if r.changed {
                                changed_label = Some("Temperature");
                                self.selected_node = GradeNode::WhiteBalance;
                            }
                            agg.merge(r);

                            let r = dr_slider(
                                ui,
                                "Tint",
                                &mut self.params.tint,
                                -100.0..=100.0,
                                0.0,
                                "",
                                0,
                                0.5,
                                SliderCue::Gradient(
                                    Color32::from_rgb(78, 184, 118),
                                    Color32::from_rgb(202, 92, 182),
                                ),
                            );
                            if r.changed {
                                changed_label = Some("Tint");
                                self.selected_node = GradeNode::WhiteBalance;
                            }
                            agg.merge(r);

                            let r = dr_slider(
                                ui,
                                "Exposure",
                                &mut self.params.exposure,
                                -5.0..=5.0,
                                0.0,
                                " EV",
                                2,
                                0.02,
                                SliderCue::None,
                            );
                            if r.changed {
                                changed_label = Some("Exposure");
                                self.selected_node = GradeNode::ToneLight;
                            }
                            agg.merge(r);

                            let r = dr_slider(
                                ui,
                                "Contrast",
                                &mut self.params.contrast,
                                -100.0..=100.0,
                                0.0,
                                "",
                                0,
                                0.5,
                                SliderCue::None,
                            );
                            if r.changed {
                                changed_label = Some("Contrast");
                                self.selected_node = GradeNode::ToneLight;
                            }
                            agg.merge(r);
                        },
                    );

                    let tone_sel = self.selected_node == GradeNode::ToneLight;
                    console_bay(
                        &mut cols[1],
                        "02",
                        "Tonal range",
                        self.node_vis.tone_light,
                        tone_sel,
                        |ui| {
                            let r = dr_slider(
                                ui,
                                "Highlights",
                                &mut self.params.highlights,
                                -100.0..=100.0,
                                0.0,
                                "",
                                0,
                                0.5,
                                SliderCue::None,
                            );
                            if r.changed {
                                changed_label = Some("Highlights");
                                self.selected_node = GradeNode::ToneLight;
                            }
                            agg.merge(r);

                            let r = dr_slider(
                                ui,
                                "Shadows",
                                &mut self.params.shadows,
                                -100.0..=100.0,
                                0.0,
                                "",
                                0,
                                0.5,
                                SliderCue::None,
                            );
                            if r.changed {
                                changed_label = Some("Shadows");
                                self.selected_node = GradeNode::ToneLight;
                            }
                            agg.merge(r);

                            let r = dr_slider(
                                ui,
                                "Whites",
                                &mut self.params.whites,
                                -100.0..=100.0,
                                0.0,
                                "",
                                0,
                                0.5,
                                SliderCue::None,
                            );
                            if r.changed {
                                changed_label = Some("Whites");
                                self.selected_node = GradeNode::ToneLight;
                            }
                            agg.merge(r);

                            let r = dr_slider(
                                ui,
                                "Blacks",
                                &mut self.params.blacks,
                                -100.0..=100.0,
                                0.0,
                                "",
                                0,
                                0.5,
                                SliderCue::None,
                            );
                            if r.changed {
                                changed_label = Some("Blacks");
                                self.selected_node = GradeNode::ToneLight;
                            }
                            agg.merge(r);
                        },
                    );

                    let col_sel = self.selected_node == GradeNode::ColorPresence;
                    console_bay(
                        &mut cols[2],
                        "04",
                        "Color & presence",
                        self.node_vis.color_presence,
                        col_sel,
                        |ui| {
                            let r = dr_slider(
                                ui,
                                "Vibrance",
                                &mut self.params.vibrance,
                                -100.0..=100.0,
                                0.0,
                                "",
                                0,
                                0.5,
                                SliderCue::Gradient(
                                    Color32::from_rgb(104, 104, 110),
                                    Color32::from_rgb(76, 178, 224),
                                ),
                            );
                            if r.changed {
                                changed_label = Some("Vibrance");
                                self.selected_node = GradeNode::ColorPresence;
                            }
                            agg.merge(r);

                            let r = dr_slider(
                                ui,
                                "Saturation",
                                &mut self.params.saturation,
                                -100.0..=100.0,
                                0.0,
                                "",
                                0,
                                0.5,
                                SliderCue::Gradient(
                                    Color32::from_rgb(104, 104, 110),
                                    Color32::from_rgb(224, 98, 78),
                                ),
                            );
                            if r.changed {
                                changed_label = Some("Saturation");
                                self.selected_node = GradeNode::ColorPresence;
                            }
                            agg.merge(r);

                            ui.add_space(8.0);
                            ui.separator();
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new("Double-click slider untuk reset")
                                    .size(10.5)
                                    .color(DR_TEXT_MUTED),
                            );
                            ui.label(
                                egui::RichText::new("Klik nomor node untuk bypass")
                                    .size(10.5)
                                    .color(DR_TEXT_MUTED),
                            );
                        },
                    );
                });
            });

        if agg.drag_started && self.drag_snapshot.is_none() {
            self.drag_snapshot = Some(before);
        }
        if agg.drag_stopped {
            if let Some(snap) = self.drag_snapshot.take()
                && snap != self.params
            {
                let label = changed_label.unwrap_or("Primary grade");
                self.commit_history(label, self.params);
            }
        } else if agg.reset_clicked && before != self.params {
            let label = changed_label.unwrap_or("Parameter");
            self.commit_history(format!("Reset {label}"), self.params);
        } else if agg.changed && self.drag_snapshot.is_none() && before != self.params {
            let label = changed_label.unwrap_or("Primary grade");
            self.commit_history(label, self.params);
        }
    }

    /// 4-Way DaVinci Resolve Primaries Color Wheels Deck (Lift / Gamma / Gain / Offset).
    fn show_color_wheels_deck(&mut self, ui: &mut Ui) {
        let before = self.params;
        let mut agg = SliderResult::default();
        let mut changed_label: Option<&'static str> = None;

        // Quiet header bar showing node 03 state + quick reset for wheels
        ui.horizontal(|ui| {
            let wheels_sel = self.selected_node == GradeNode::ColorWheels;
            ui.label(
                egui::RichText::new("03")
                    .monospace()
                    .size(10.5)
                    .color(if wheels_sel { DR_AMBER } else { DR_TEXT_MUTED }),
            );
            ui.label(
                egui::RichText::new("Primaries color wheels")
                    .size(11.5)
                    .color(if wheels_sel { DR_TEXT } else { DR_TEXT_SECONDARY }),
            );
            if !self.node_vis.color_wheels {
                ui.label(
                    egui::RichText::new("Bypassed")
                        .size(10.5)
                        .color(DR_RED),
                );
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_reset = self.params.has_wheel_grade();
                if dr_tool_button(
                    ui,
                    UiIcon::Reset,
                    "Reset wheels",
                    ToolButtonTone::Neutral,
                    can_reset,
                )
                .on_hover_text("Reset Lift, Gamma, Gain, dan Offset ke netral")
                .clicked()
                {
                    let mut next = self.params;
                    next.lift = ColorWheel::neutral();
                    next.gamma = ColorWheel::neutral();
                    next.gain = ColorWheel::neutral();
                    next.offset = ColorWheel::neutral();
                    self.apply_params_with_history("Reset color wheels", next);
                    self.selected_node = GradeNode::ColorWheels;
                }

                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("Shift+drag halus · Double-click reset")
                        .size(10.5)
                        .color(DR_TEXT_MUTED),
                );
            });
        });
        ui.add_space(6.0);

        egui::ScrollArea::vertical()
            .id_salt("dr_wheels_scroll")
            .show(ui, |ui| {
                ui.columns(4, |cols| {
                    let r = draw_color_wheel(&mut cols[0], "Lift", &mut self.params.lift);
                    if r.changed {
                        changed_label = Some("Lift wheel");
                        self.selected_node = GradeNode::ColorWheels;
                    }
                    agg.merge(r);

                    let r = draw_color_wheel(&mut cols[1], "Gamma", &mut self.params.gamma);
                    if r.changed {
                        changed_label = Some("Gamma wheel");
                        self.selected_node = GradeNode::ColorWheels;
                    }
                    agg.merge(r);

                    let r = draw_color_wheel(&mut cols[2], "Gain", &mut self.params.gain);
                    if r.changed {
                        changed_label = Some("Gain wheel");
                        self.selected_node = GradeNode::ColorWheels;
                    }
                    agg.merge(r);

                    let r = draw_color_wheel(&mut cols[3], "Offset", &mut self.params.offset);
                    if r.changed {
                        changed_label = Some("Offset wheel");
                        self.selected_node = GradeNode::ColorWheels;
                    }
                    agg.merge(r);
                });
            });

        if agg.drag_started && self.drag_snapshot.is_none() {
            self.drag_snapshot = Some(before);
        }
        if agg.drag_stopped {
            if let Some(snap) = self.drag_snapshot.take()
                && snap != self.params
            {
                let label = changed_label.unwrap_or("Color wheels");
                self.commit_history(label, self.params);
            }
        } else if agg.reset_clicked && before != self.params {
            let label = changed_label.unwrap_or("Color wheel");
            self.commit_history(format!("Reset {label}"), self.params);
        } else if agg.changed && self.drag_snapshot.is_none() && before != self.params {
            let label = changed_label.unwrap_or("Color wheels");
            self.commit_history(label, self.params);
        }
    }

    /// DaVinci Resolve-style Custom Tone Curves Deck (Master Y + R / G / B monotone splines).
    fn show_curves_deck(&mut self, ui: &mut Ui) {
        let before = self.params;
        let mut agg = SliderResult::default();

        // Top quiet header bar showing node 05 state + channel/all reset controls
        ui.horizontal(|ui| {
            let curves_sel = self.selected_node == GradeNode::ToneCurves;
            ui.label(
                egui::RichText::new("05")
                    .monospace()
                    .size(10.5)
                    .color(if curves_sel { DR_AMBER } else { DR_TEXT_MUTED }),
            );
            ui.label(
                egui::RichText::new("Custom tone curves")
                    .size(11.5)
                    .color(if curves_sel { DR_TEXT } else { DR_TEXT_SECONDARY }),
            );
            if !self.node_vis.curves {
                ui.label(egui::RichText::new("Bypassed").size(10.5).color(DR_RED));
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let any_mod = self.params.has_curves_grade();
                if dr_tool_button(
                    ui,
                    UiIcon::Reset,
                    "Reset curves",
                    ToolButtonTone::Neutral,
                    any_mod,
                )
                .on_hover_text("Reset semua channel kurva (Y, R, G, B) ke linear")
                .clicked()
                {
                    let mut next = self.params;
                    next.curves = ToneCurves::linear();
                    self.curve_drag_pt = None;
                    self.apply_params_with_history("Reset all curves", next);
                    self.selected_node = GradeNode::ToneCurves;
                }

                let ch_mod = !self.params.curves.channel(self.active_curve_ch).is_linear();
                if ui
                    .add_enabled(
                        ch_mod,
                        egui::Button::new(
                            egui::RichText::new("Reset ch")
                                .size(11.0)
                                .color(if ch_mod { DR_TEXT_SECONDARY } else { DR_TEXT_MUTED }),
                        )
                        .min_size(Vec2::new(0.0, 24.0)),
                    )
                    .on_hover_text("Reset channel kurva yang sedang aktif")
                    .clicked()
                {
                    let mut next = self.params;
                    *next.curves.channel_mut(self.active_curve_ch) = CurveChannel::linear();
                    self.curve_drag_pt = None;
                    self.apply_params_with_history("Reset curve channel", next);
                    self.selected_node = GradeNode::ToneCurves;
                }
            });
        });
        ui.add_space(6.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;

            // Left control bay: channel selectors & quick studio curve shapes
            egui::Frame::NONE
                .fill(DR_BG_WELL)
                .stroke(Stroke::new(1.0, DR_BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(176.0);
                    ui.spacing_mut().item_spacing.y = 6.0;

                    ui.label(
                        egui::RichText::new("Channel")
                            .size(10.5)
                            .color(DR_TEXT_MUTED),
                    );
                    let ch_specs = [
                        (CurveChannelId::Master, "Y Master", DR_TEXT),
                        (CurveChannelId::Red, "Red", Color32::from_rgb(235, 92, 86)),
                        (CurveChannelId::Green, "Green", Color32::from_rgb(88, 206, 134)),
                        (CurveChannelId::Blue, "Blue", Color32::from_rgb(96, 162, 238)),
                    ];
                    egui::Grid::new("dr_curve_ch_grid")
                        .num_columns(2)
                        .spacing([4.0, 4.0])
                        .show(ui, |ui| {
                            for (idx, (ch_id, lbl, tint)) in ch_specs.into_iter().enumerate() {
                                let active = self.active_curve_ch == ch_id;
                                let modified = !self.params.curves.channel(ch_id).is_linear();
                                let btn_text = if modified {
                                    format!("{lbl} *")
                                } else {
                                    lbl.to_string()
                                };
                                let btn = egui::Button::new(
                                    egui::RichText::new(btn_text)
                                        .size(11.0)
                                        .color(if active { tint } else { DR_TEXT_SECONDARY }),
                                )
                                .fill(if active { DR_BG_CARD } else { DR_BG_PANEL })
                                .stroke(Stroke::new(
                                    1.0,
                                    if active { tint } else { DR_BORDER_SUBTLE },
                                ))
                                .corner_radius(CornerRadius::same(4))
                                .min_size(Vec2::new(82.0, 24.0));
                                if ui.add(btn).clicked() {
                                    self.active_curve_ch = ch_id;
                                    self.curve_drag_pt = None;
                                }
                                if idx % 2 == 1 {
                                    ui.end_row();
                                }
                            }
                        });

                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new("Quick shapes")
                            .size(10.5)
                            .color(DR_TEXT_MUTED),
                    );
                    let shapes: [(&str, fn() -> CurveChannel); 4] = [
                        ("Linear", CurveChannel::linear),
                        ("Soft S", CurveChannel::preset_soft_s),
                        ("Film matte", CurveChannel::preset_film_matte),
                        ("Punch S", CurveChannel::preset_punch_s),
                    ];
                    egui::Grid::new("dr_curve_shape_grid")
                        .num_columns(2)
                        .spacing([4.0, 4.0])
                        .show(ui, |ui| {
                            for (idx, (name, builder)) in shapes.into_iter().enumerate() {
                                let btn = egui::Button::new(
                                    egui::RichText::new(name)
                                        .size(10.5)
                                        .color(DR_TEXT_SECONDARY),
                                )
                                .fill(DR_BG_PANEL)
                                .stroke(Stroke::new(1.0, DR_BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(4))
                                .min_size(Vec2::new(82.0, 22.0));
                                if ui.add(btn).clicked() {
                                    let mut next = self.params;
                                    *next.curves.channel_mut(self.active_curve_ch) = builder();
                                    self.curve_drag_pt = None;
                                    self.apply_params_with_history(
                                        format!("Curve: {name}"),
                                        next,
                                    );
                                    self.selected_node = GradeNode::ToneCurves;
                                }
                                if idx % 2 == 1 {
                                    ui.end_row();
                                }
                            }
                        });

                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new("Klik tambah · Klik kanan hapus")
                            .size(9.5)
                            .color(DR_TEXT_MUTED),
                    );
                });

            // Right hero interactive spline canvas with live histogram backdrop
            let r = draw_tone_curve_editor(
                ui,
                self.active_curve_ch,
                &mut self.params.curves,
                &mut self.curve_drag_pt,
                &self.histogram,
            );
            if r.changed {
                self.selected_node = GradeNode::ToneCurves;
            }
            agg.merge(r);
        });

        let ch_name = match self.active_curve_ch {
            CurveChannelId::Master => "Master curve",
            CurveChannelId::Red => "Red curve",
            CurveChannelId::Green => "Green curve",
            CurveChannelId::Blue => "Blue curve",
        };
        if agg.drag_started && self.drag_snapshot.is_none() {
            self.drag_snapshot = Some(before);
        }
        if agg.drag_stopped {
            if let Some(snap) = self.drag_snapshot.take()
                && snap != self.params
            {
                self.commit_history(ch_name, self.params);
            }
        } else if agg.reset_clicked && before != self.params {
            self.commit_history(format!("Edit {ch_name}"), self.params);
        } else if agg.changed && self.drag_snapshot.is_none() && before != self.params {
            self.commit_history(ch_name, self.params);
        }
    }

    fn show_history_deck(&mut self, ui: &mut Ui) {
        let mut jump_to: Option<usize> = None;
        egui::ScrollArea::vertical()
            .id_salt("dr_history_scroll")
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (i, (label, _)) in self.history.iter().enumerate() {
                    let is_cur = i == self.history_index;
                    let is_future = i > self.history_index;
                    let row_w = ui.available_width();
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(row_w, 24.0), Sense::click());
                    let painter = ui.painter();

                    if is_cur {
                        painter.rect_filled(rect, CornerRadius::same(4), DR_BG_CARD);
                        painter.rect_stroke(
                            rect,
                            CornerRadius::same(4),
                            Stroke::new(1.0, DR_BORDER_SUBTLE),
                            StrokeKind::Inside,
                        );
                        paint_top_highlight(painter, rect);
                    } else if resp.hovered() {
                        painter.rect_filled(rect, CornerRadius::same(4), DR_BG_HOVER);
                    }

                    painter.text(
                        Pos2::new(rect.left() + 10.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        format!("{:02}", i + 1),
                        FontId::monospace(10.5),
                        if is_cur { DR_AMBER } else { DR_TEXT_MUTED },
                    );
                    painter.text(
                        Pos2::new(rect.left() + 34.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(11.5),
                        if is_cur {
                            DR_TEXT
                        } else if is_future {
                            DR_TEXT_MUTED
                        } else {
                            DR_TEXT_SECONDARY
                        },
                    );

                    if resp.clicked() {
                        jump_to = Some(i);
                    }
                }
            });
        if let Some(idx) = jump_to {
            self.jump_history(idx);
        }
    }

    /// Upper-Left Panel: Gallery (Stills & Looks with live 5-swatch previews).
    fn show_gallery_panel(&mut self, ui: &mut Ui) {
        if !self.show_gallery {
            return;
        }

        egui::Panel::left("dr_gallery_panel")
            .default_size(224.0)
            .size_range(192.0..=288.0)
            .frame(
                egui::Frame::NONE
                    .fill(DR_BG_PANEL)
                    .stroke(Stroke::new(1.0, DR_BORDER_DARK))
                    .inner_margin(Margin::same(8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Gallery")
                            .strong()
                            .size(12.0)
                            .color(DR_TEXT),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("+ Still")
                                        .size(11.0)
                                        .color(DR_TEXT_SECONDARY),
                                )
                                .min_size(Vec2::new(0.0, 24.0)),
                            )
                            .on_hover_text("Grab still dari grade aktif (Ctrl+G)")
                            .clicked()
                        {
                            self.grab_still();
                        }
                    });
                });
                ui.add_space(8.0);

                egui::ScrollArea::vertical()
                    .id_salt("dr_gallery_scroll")
                    .show(ui, |ui| {
                        if !self.user_stills.is_empty() {
                            ui.label(
                                egui::RichText::new("Session stills")
                                    .size(11.0)
                                    .color(DR_TEXT_MUTED),
                            );
                            ui.add_space(4.0);
                            let stills = self.user_stills.clone();
                            for (name, p) in stills {
                                let active = self.params == p;
                                if draw_still_card(ui, &name, &p, active).clicked() {
                                    self.apply_params_with_history(format!("Apply {name}"), p);
                                    self.set_status(
                                        format!("{name} diterapkan"),
                                        StatusKind::Info,
                                    );
                                }
                                ui.add_space(4.0);
                            }
                            ui.add_space(8.0);
                            ui.separator();
                            ui.add_space(8.0);
                        }

                        ui.label(
                            egui::RichText::new("Looks")
                                .size(11.0)
                                .color(DR_TEXT_MUTED),
                        );
                        ui.add_space(4.0);

                        for (name, p) in GradeParams::built_in_presets() {
                            let active = self.params == p;
                            if draw_still_card(ui, name, &p, active).clicked() {
                                self.apply_params_with_history(format!("Look: {name}"), p);
                                self.set_status(
                                    format!("Look '{name}' diterapkan"),
                                    StatusKind::Info,
                                );
                            }
                            ui.add_space(4.0);
                        }

                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let half = (ui.available_width() - 8.0) * 0.5;
                            if ui
                                .add_sized(
                                    [half, 24.0],
                                    egui::Button::new(
                                        egui::RichText::new("Export .json")
                                            .size(11.0)
                                            .color(DR_TEXT_SECONDARY),
                                    ),
                                )
                                .clicked()
                            {
                                self.save_preset_dialog();
                            }
                            if ui
                                .add_sized(
                                    [half, 24.0],
                                    egui::Button::new(
                                        egui::RichText::new("Import .json")
                                            .size(11.0)
                                            .color(DR_TEXT_SECONDARY),
                                    ),
                                )
                                .clicked()
                            {
                                self.load_preset_dialog();
                            }
                        });
                    });
            });
    }

    /// Upper-Right Panel: Interactive Serial Node Graph.
    fn show_node_graph_panel(&mut self, ui: &mut Ui) {
        if !self.show_nodes {
            return;
        }

        egui::Panel::right("dr_node_graph_panel")
            .default_size(256.0)
            .size_range(224.0..=320.0)
            .frame(
                egui::Frame::NONE
                    .fill(DR_BG_PANEL)
                    .stroke(Stroke::new(1.0, DR_BORDER_DARK))
                    .inner_margin(Margin::same(8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Nodes")
                            .strong()
                            .size(12.0)
                            .color(DR_TEXT),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let all_on = self.node_vis.white_balance
                            && self.node_vis.tone_light
                            && self.node_vis.color_wheels
                            && self.node_vis.color_presence
                            && self.node_vis.curves;
                        if ui
                            .add_enabled(
                                !all_on,
                                egui::Button::new(
                                    egui::RichText::new("Enable all")
                                        .size(11.0)
                                        .color(DR_TEXT_SECONDARY),
                                )
                                .min_size(Vec2::new(0.0, 24.0)),
                            )
                            .clicked()
                        {
                            self.node_vis = LayerVisibility::default();
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("Bypass")
                                        .size(11.0)
                                        .color(DR_TEXT_SECONDARY),
                                )
                                .min_size(Vec2::new(0.0, 24.0)),
                            )
                            .on_hover_text("Toggle bypass node terpilih (Ctrl+D)")
                            .clicked()
                        {
                            self.toggle_selected_node_bypass();
                        }
                    });
                });
                ui.add_space(8.0);

                let prev_node = self.selected_node;
                draw_dr_node_graph(ui, &mut self.node_vis, &mut self.selected_node, &self.params);
                if self.selected_node != prev_node {
                    self.console_tab = match self.selected_node {
                        GradeNode::ColorWheels => ConsoleTab::ColorWheels,
                        GradeNode::ToneCurves => ConsoleTab::Curves,
                        _ => ConsoleTab::Primaries,
                    };
                }
            });
    }

    /// Upper-Center Hero Moment: Color Viewer.
    fn show_viewer(&mut self, ui: &mut Ui) {
        let hold_bypass = ui.ctx().input(|i| i.key_down(Key::Backslash));
        let bypass = self.bypass_toggle || hold_bypass;
        let cur_frame = self.media.current_frame();
        let effective = self.effective_params();

        self.refresh_scopes_if_needed(&cur_frame, effective, bypass);

        egui::CentralPanel::no_frame()
            .frame(egui::Frame::NONE.fill(DR_BG_VIEWER))
            .show(ui, |ui| {
                egui::Frame::NONE
                    .fill(DR_BG_PANEL)
                    .stroke(Stroke::new(1.0, DR_BORDER_DARK))
                    .inner_margin(Margin::symmetric(12, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt("dr_zoom_combo")
                                .selected_text(if self.fit_to_view {
                                    format!("Fit ({:.0}%)", self.zoom * 100.0)
                                } else {
                                    format!("{:.0}%", self.zoom * 100.0)
                                })
                                .width(88.0)
                                .show_ui(ui, |ui| {
                                    if ui.selectable_label(self.fit_to_view, "Fit (0)").clicked() {
                                        self.fit_to_view = true;
                                        self.pan = Vec2::ZERO;
                                    }
                                    for (lbl, z) in [("50%", 0.5), ("100% (1)", 1.0), ("200%", 2.0)]
                                    {
                                        if ui
                                            .selectable_label(
                                                !self.fit_to_view && (self.zoom - z).abs() < 0.01,
                                                lbl,
                                            )
                                            .clicked()
                                        {
                                            self.fit_to_view = false;
                                            self.zoom = z;
                                            self.pan = Vec2::ZERO;
                                        }
                                    }
                                });

                            ui.separator();

                            ui.label(
                                egui::RichText::new(format!(
                                    "{} × {}  ·  {}-bit linear GPU",
                                    cur_frame.width, cur_frame.height, cur_frame.source_bit_depth
                                ))
                                .monospace()
                                .size(11.0)
                                .color(DR_TEXT_MUTED),
                            );

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if dr_tool_button(
                                        ui,
                                        UiIcon::Power,
                                        if bypass { "Bypassed" } else { "Grade" },
                                        if bypass {
                                            ToolButtonTone::Danger
                                        } else {
                                            ToolButtonTone::Neutral
                                        },
                                        true,
                                    )
                                    .on_hover_text("Bypass semua grade (Shift+D atau tahan \\)")
                                    .clicked()
                                    {
                                        self.bypass_toggle = !self.bypass_toggle;
                                    }

                                    if dr_tool_button(
                                        ui,
                                        UiIcon::SplitWipe,
                                        "Wipe",
                                        if self.split_view {
                                            ToolButtonTone::Accent
                                        } else {
                                            ToolButtonTone::Neutral
                                        },
                                        true,
                                    )
                                    .on_hover_text("Before / After split wipe (Ctrl+W)")
                                    .clicked()
                                    {
                                        self.split_view = !self.split_view;
                                    }

                                    if dr_tool_button(
                                        ui,
                                        UiIcon::Eyedropper,
                                        "Picker",
                                        if self.pixel_probe_active {
                                            ToolButtonTone::Accent
                                        } else {
                                            ToolButtonTone::Neutral
                                        },
                                        true,
                                    )
                                    .on_hover_text("Sample RGB & Luma pada Viewer")
                                    .clicked()
                                    {
                                        self.pixel_probe_active = !self.pixel_probe_active;
                                    }
                                },
                            );
                        });
                    });

                let full_avail = ui.available_rect_before_wrap();
                let footer_h = 24.0;
                let canvas_rect = Rect::from_min_max(
                    full_avail.min,
                    Pos2::new(
                        full_avail.max.x,
                        (full_avail.max.y - footer_h).max(full_avail.min.y + 48.0),
                    ),
                );
                let response = ui.allocate_rect(canvas_rect, Sense::click_and_drag());

                let img_w = cur_frame.width.max(1) as f32;
                let img_h = cur_frame.height.max(1) as f32;

                if self.fit_to_view {
                    let margin = 32.0;
                    let avail_w = (canvas_rect.width() - margin).max(32.0);
                    let avail_h = (canvas_rect.height() - margin).max(32.0);
                    self.zoom = (avail_w / img_w).min(avail_h / img_h).clamp(0.05, 8.0);
                    self.pan = Vec2::ZERO;
                }

                if response.hovered() {
                    let scroll_y = ui.ctx().input(|i| i.smooth_scroll_delta.y);
                    if scroll_y.abs() > 0.1 {
                        let factor = (1.0 + scroll_y * 0.0025).clamp(0.75, 1.35);
                        let old_zoom = self.zoom;
                        let new_zoom = (old_zoom * factor).clamp(0.1, 16.0);
                        if (new_zoom - old_zoom).abs() > 1e-5 {
                            self.fit_to_view = false;
                            if let Some(pointer) = ui.ctx().pointer_hover_pos() {
                                let rel = pointer - canvas_rect.center() - self.pan;
                                self.pan -= rel * (new_zoom / old_zoom - 1.0);
                            }
                            self.zoom = new_zoom;
                        }
                    }
                }

                let display_size = Vec2::new(img_w * self.zoom, img_h * self.zoom);
                let img_center = canvas_rect.center() + self.pan;
                let image_rect = Rect::from_center_size(img_center, display_size);

                let cw = canvas_rect.width().max(1.0);
                let ch = canvas_rect.height().max(1.0);
                let img_rect_norm = [
                    (image_rect.left() - canvas_rect.left()) / cw,
                    (image_rect.top() - canvas_rect.top()) / ch,
                    (image_rect.right() - canvas_rect.left()) / cw,
                    (image_rect.bottom() - canvas_rect.top()) / ch,
                ];

                let paint_cb = egui_wgpu::Callback::new_paint_callback(
                    canvas_rect,
                    ViewportPaintCallback {
                        frame: std::sync::Arc::clone(&cur_frame),
                        params: effective,
                        bypass,
                        split_enabled: self.split_view && !bypass,
                        split_x: self.split_x,
                        img_rect: img_rect_norm,
                    },
                );
                ui.painter().add(paint_cb);
                draw_viewer_frame(ui, image_rect, canvas_rect);

                let dragging_split = if self.split_view && !bypass {
                    draw_split_overlay(ui, canvas_rect, image_rect, &mut self.split_x)
                } else {
                    false
                };

                if self.pixel_probe_active
                    && response.hovered()
                    && let Some(pos) = ui.ctx().pointer_hover_pos()
                    && image_rect.contains(pos)
                {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                    let u = ((pos.x - image_rect.left()) / image_rect.width().max(1.0))
                        .clamp(0.0, 1.0);
                    let v = ((pos.y - image_rect.top()) / image_rect.height().max(1.0))
                        .clamp(0.0, 1.0);
                    let lin = cur_frame.sample_linear_rgb(u, v);
                    let show_orig = bypass || (self.split_view && u < self.split_x);
                    let srgb_f = if show_orig {
                        [
                            linear_to_srgb_channel_unclamped(lin[0]).clamp(0.0, 1.0),
                            linear_to_srgb_channel_unclamped(lin[1]).clamp(0.0, 1.0),
                            linear_to_srgb_channel_unclamped(lin[2]).clamp(0.0, 1.0),
                        ]
                    } else {
                        apply_grade_cpu(lin, &effective)
                    };
                    self.sampled_pixel = Some(SampledPixel {
                        x: ((u * cur_frame.width.saturating_sub(1) as f32).round() as u32)
                            .min(cur_frame.width.saturating_sub(1)),
                        y: ((v * cur_frame.height.saturating_sub(1) as f32).round() as u32)
                            .min(cur_frame.height.saturating_sub(1)),
                        srgb: [
                            (srgb_f[0] * 255.0).round() as u8,
                            (srgb_f[1] * 255.0).round() as u8,
                            (srgb_f[2] * 255.0).round() as u8,
                        ],
                        luma_pct: dot_luma(srgb_f) * 100.0,
                    });
                }

                if !dragging_split && !self.pixel_probe_active && response.dragged() {
                    self.fit_to_view = false;
                    self.pan += response.drag_delta();
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }

                if response.double_clicked() {
                    if self.fit_to_view {
                        self.fit_to_view = false;
                        self.zoom = 1.0;
                        self.pan = Vec2::ZERO;
                    } else {
                        self.fit_to_view = true;
                        self.pan = Vec2::ZERO;
                    }
                }

                if bypass {
                    let pill = Rect::from_min_size(
                        canvas_rect.left_top() + Vec2::new(12.0, 12.0),
                        Vec2::new(112.0, 24.0),
                    );
                    let painter = ui.painter_at(canvas_rect);
                    painter.rect_filled(pill, CornerRadius::same(4), DR_RED);
                    painter.text(
                        pill.center(),
                        egui::Align2::CENTER_CENTER,
                        "Grade bypassed",
                        FontId::proportional(11.0),
                        Color32::WHITE,
                    );
                }

                if !ui.ctx().input(|i| i.raw.hovered_files.is_empty()) {
                    let painter = ui.painter_at(canvas_rect);
                    painter.rect_filled(
                        canvas_rect,
                        CornerRadius::ZERO,
                        Color32::from_rgba_unmultiplied(232, 150, 58, 28),
                    );
                    painter.rect_stroke(
                        canvas_rect.shrink(12.0),
                        CornerRadius::same(6),
                        Stroke::new(1.5, DR_AMBER),
                        StrokeKind::Inside,
                    );
                    painter.text(
                        canvas_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Lepaskan gambar atau file look (.json) ke Viewer",
                        FontId::proportional(14.0),
                        DR_TEXT,
                    );
                }

                egui::Frame::NONE
                    .fill(DR_BG_WELL)
                    .stroke(Stroke::new(1.0, DR_BORDER_DARK))
                    .inner_margin(Margin::symmetric(12, 4))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            if let Some(sp) = self.sampled_pixel {
                                let col = Color32::from_rgb(sp.srgb[0], sp.srgb[1], sp.srgb[2]);
                                let (sw, _) =
                                    ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                                ui.painter().rect_filled(sw, CornerRadius::same(2), col);
                                ui.painter().rect_stroke(
                                    sw,
                                    CornerRadius::same(2),
                                    Stroke::new(1.0, DR_BORDER_SUBTLE),
                                    StrokeKind::Inside,
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "R:{:>3}  G:{:>3}  B:{:>3}   #{:02X}{:02X}{:02X}   Y:{:.0}%   ({}, {})",
                                        sp.srgb[0],
                                        sp.srgb[1],
                                        sp.srgb[2],
                                        sp.srgb[0],
                                        sp.srgb[1],
                                        sp.srgb[2],
                                        sp.luma_pct,
                                        sp.x,
                                        sp.y
                                    ))
                                    .monospace()
                                    .size(11.0)
                                    .color(DR_TEXT),
                                );
                            } else {
                                ui.label(
                                    egui::RichText::new(
                                        "Scroll zoom  ·  Drag pan  ·  Double-click Fit/100%  ·  Tahan \\ bypass",
                                    )
                                    .size(10.5)
                                    .color(DR_TEXT_MUTED),
                                );
                            }
                        });
                    });
            });
    }

    fn show_modals(&mut self, ctx: &egui::Context) {
        if self.show_shortcuts_modal {
            egui::Window::new("Keyboard shortcuts")
                .collapsible(false)
                .resizable(false)
                .open(&mut self.show_shortcuts_modal)
                .show(ctx, |ui| {
                    egui::Frame::NONE
                        .inner_margin(Margin::same(4))
                        .show(ui, |ui| {
                            egui::Grid::new("dr_shortcuts_grid")
                                .spacing([16.0, 8.0])
                                .show(ui, |ui| {
                                    for (k, d) in [
                                        ("Ctrl+O", "Import media"),
                                        ("Ctrl+S", "Export graded image (GPU)"),
                                        ("Ctrl+Z / Ctrl+Y", "Undo / Redo"),
                                        ("Ctrl+D", "Bypass node terpilih"),
                                        ("Shift+D / \\", "Bypass semua grade"),
                                        ("Ctrl+W", "Toggle Image Wipe"),
                                        ("Ctrl+G", "Grab still ke Gallery"),
                                        ("0 / Shift+Z", "Zoom Fit ke Viewer"),
                                        ("1", "Zoom 100% (1:1)"),
                                        ("Double-click", "Reset parameter ke 0"),
                                    ] {
                                        draw_keycap(ui, k);
                                        ui.label(
                                            egui::RichText::new(d)
                                                .size(12.0)
                                                .color(DR_TEXT_SECONDARY),
                                        );
                                        ui.end_row();
                                    }
                                });
                        });
                });
        }

        if self.show_about_modal {
            egui::Window::new("About Kromabay")
                .collapsible(false)
                .resizable(false)
                .open(&mut self.show_about_modal)
                .show(ctx, |ui| {
                    egui::Frame::NONE
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    egui::RichText::new("Kromabay 0.3.0")
                                        .strong()
                                        .size(16.0)
                                        .color(DR_TEXT),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(
                                        "GPU-accelerated color grading studio untuk Linux & Windows",
                                    )
                                    .size(12.0)
                                    .color(DR_TEXT_SECONDARY),
                                );
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Rust · egui · wgpu 16-bit linear float\n{}",
                                        self.gpu_info
                                    ))
                                    .monospace()
                                    .size(11.0)
                                    .color(DR_TEXT_MUTED),
                                );
                            });
                        });
                });
        }
    }
}

/// Structured dropdown menu row with clean right-aligned monospace shortcut hint.
fn menu_action(ui: &mut Ui, label: &str, shortcut: &str, enabled: bool) -> bool {
    let w = ui.available_width().max(216.0);
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(w, 24.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let painter = ui.painter();

    if enabled && resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(4), DR_BG_HOVER);
    }

    let fg = if enabled {
        DR_TEXT
    } else {
        Color32::from_rgb(80, 80, 86)
    };
    painter.text(
        Pos2::new(rect.left() + 8.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        fg,
    );
    if !shortcut.is_empty() {
        painter.text(
            Pos2::new(rect.right() - 8.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            shortcut,
            FontId::monospace(10.5),
            DR_TEXT_MUTED,
        );
    }

    enabled && resp.clicked()
}

/// Structured dropdown menu toggle row with clean indicator dot and right-aligned shortcut.
fn menu_toggle(ui: &mut Ui, flag: &mut bool, label: &str, shortcut: &str) {
    let w = ui.available_width().max(216.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());
    let painter = ui.painter();

    if resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(4), DR_BG_HOVER);
    }

    let dot_pos = Pos2::new(rect.left() + 12.0, rect.center().y);
    if *flag {
        painter.circle_filled(dot_pos, 3.0, DR_AMBER);
    } else {
        painter.circle_stroke(dot_pos, 3.0, Stroke::new(1.0, DR_TEXT_MUTED));
    }

    painter.text(
        Pos2::new(rect.left() + 24.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        DR_TEXT,
    );
    if !shortcut.is_empty() {
        painter.text(
            Pos2::new(rect.right() - 8.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            shortcut,
            FontId::monospace(10.5),
            DR_TEXT_MUTED,
        );
    }

    if resp.clicked() {
        *flag = !*flag;
    }
}

fn draw_keycap(ui: &mut Ui, key: &str) {
    let galley = ui
        .painter()
        .layout_no_wrap(key.to_string(), FontId::monospace(11.0), DR_TEXT);
    let size = Vec2::new((galley.size().x + 12.0).ceil(), 22.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(4), DR_BG_CARD);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, DR_BORDER_SUBTLE),
        StrokeKind::Inside,
    );
    painter.galley(
        Pos2::new(rect.left() + 6.0, rect.center().y - galley.size().y * 0.5),
        galley,
        DR_TEXT,
    );
}

fn resolve_toggle_pill(ui: &mut Ui, flag: &mut bool, label: &str) {
    let active = *flag;
    let btn = egui::Button::new(
        egui::RichText::new(label)
            .size(11.5)
            .color(if active { DR_TEXT } else { DR_TEXT_MUTED }),
    )
    .fill(if active {
        DR_BG_CARD
    } else {
        Color32::TRANSPARENT
    })
    .stroke(Stroke::new(
        1.0,
        if active {
            DR_BORDER_SUBTLE
        } else {
            Color32::TRANSPARENT
        },
    ))
    .corner_radius(CornerRadius::same(4))
    .min_size(Vec2::new(0.0, 24.0));
    if ui.add(btn).clicked() {
        *flag = !*flag;
    }
}

fn resolve_page_tab(ui: &mut Ui, icon: UiIcon, label: &str, active: bool) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(12.0), DR_TEXT);
    let icon_sz = 14.0;
    let gap = 6.0;
    let pad_x = 12.0;
    let width = (pad_x * 2.0 + icon_sz + gap + galley.size().x).max(80.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width.ceil(), 24.0), Sense::click());
    let painter = ui.painter();

    if resp.hovered() && !active {
        painter.rect_filled(rect, CornerRadius::same(4), DR_BG_CARD);
    }

    let fg = if active {
        DR_TEXT
    } else if resp.hovered() {
        DR_TEXT_SECONDARY
    } else {
        DR_TEXT_MUTED
    };
    let icon_fg = if active { DR_AMBER } else { fg };

    let content_w = icon_sz + gap + galley.size().x;
    let start_x = rect.center().x - content_w * 0.5;
    let icon_rect = Rect::from_center_size(
        Pos2::new(start_x + icon_sz * 0.5, rect.center().y),
        Vec2::splat(icon_sz),
    );
    paint_icon(painter, icon_rect, icon, icon_fg);
    painter.galley(
        Pos2::new(start_x + icon_sz + gap, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );

    if active {
        painter.line_segment(
            [
                Pos2::new(rect.left() + 8.0, rect.bottom() - 1.0),
                Pos2::new(rect.right() - 8.0, rect.bottom() - 1.0),
            ],
            Stroke::new(2.0, DR_AMBER),
        );
    }

    resp
}

fn console_bay(
    ui: &mut Ui,
    index: &str,
    title: &str,
    node_enabled: bool,
    selected: bool,
    add_contents: impl FnOnce(&mut Ui),
) {
    egui::Frame::NONE
        .fill(DR_BG_WELL)
        .stroke(Stroke::new(
            1.0,
            if selected { DR_AMBER } else { DR_BORDER_SUBTLE },
        ))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(index)
                        .monospace()
                        .size(10.5)
                        .color(if selected { DR_AMBER } else { DR_TEXT_MUTED }),
                );
                ui.label(
                    egui::RichText::new(title)
                        .size(11.5)
                        .color(if selected { DR_TEXT } else { DR_TEXT_SECONDARY }),
                );
                if !node_enabled {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new("Bypassed")
                                .size(10.5)
                                .color(DR_RED),
                        );
                    });
                }
            });
            ui.add_space(4.0);
            add_contents(ui);
        });
}

fn info_row(ui: &mut Ui, key: &str, val: &str, mono_value: bool) {
    ui.label(
        egui::RichText::new(key)
            .size(11.5)
            .color(DR_TEXT_MUTED),
    );
    let mut rt = egui::RichText::new(val).size(11.5).color(DR_TEXT);
    if mono_value {
        rt = rt.monospace();
    }
    ui.label(rt);
    ui.end_row();
}

impl eframe::App for KromabayApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.poll_background_events();

        let ctx = ui.ctx().clone();
        self.handle_shortcuts_and_drops(&ctx, frame);

        // DaVinci Resolve Color Page layout order:
        // 1. Top Menu & Workspace Strip
        // 2. Bottom Page Switcher Dock (Media | Color | Deliver)
        // 3. Lower Full-Width Grading Console (Primaries Deck + Right Live Scopes)
        // 4. Upper-Left Gallery (Stills & Looks)
        // 5. Upper-Right Interactive Serial Node Graph
        // 6. Upper-Center Hero Color Viewer
        self.show_top_bar(ui, frame);
        self.show_page_dock(ui, frame);
        self.show_lower_console(ui);
        self.show_gallery_panel(ui);
        self.show_node_graph_panel(ui);
        self.show_viewer(ui);
        self.show_modals(&ctx);
    }
}
