use egui::{
    Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
    Visuals,
};

use crate::grading::{
    ColorWheel, CurveChannelId, GradeParams, HistogramData, LayerVisibility, ParadeData,
    ToneCurves, VectorscopeData, apply_grade_cpu, hsv_to_rgb, srgb_to_bt709_uv,
    wheel_xy_to_rgb_delta,
};

// Neutral Graphite Dark palette for color-accurate DI grading suites (zero color cast)
pub const DR_BG_VIEWER: Color32 = Color32::from_rgb(15, 15, 16); // #0F0F10 deepest viewer matte
pub const DR_BG_WELL: Color32 = Color32::from_rgb(20, 20, 21); // #141415 recessed well (nodes/scopes/bays)
pub const DR_BG_PANEL: Color32 = Color32::from_rgb(25, 25, 27); // #19191B primary panels
pub const DR_BG_HEADER: Color32 = Color32::from_rgb(29, 29, 32); // #1D1D20 top bar & page dock
pub const DR_BG_CARD: Color32 = Color32::from_rgb(35, 35, 37); // #232325 raised controls & cards
pub const DR_BG_HOVER: Color32 = Color32::from_rgb(44, 44, 48); // #2C2C30 subtle neutral hover
pub const DR_BORDER_DARK: Color32 = Color32::from_rgb(12, 12, 13); // #0C0C0D panel seam
// Premultiplied alpha: #EDEDED @ ~8% alpha (19,19,19,20) & #FFFFFF @ ~10% alpha (26,26,26,26)
pub const DR_BORDER_SUBTLE: Color32 = Color32::from_rgba_premultiplied(19, 19, 19, 20);
pub const DR_TOP_HIGHLIGHT: Color32 = Color32::from_rgba_premultiplied(26, 26, 26, 26);

pub const DR_TEXT: Color32 = Color32::from_rgb(237, 237, 237); // #EDEDED primary text
pub const DR_TEXT_SECONDARY: Color32 = Color32::from_rgb(161, 161, 166); // #A1A1A6 secondary text
pub const DR_TEXT_MUTED: Color32 = Color32::from_rgb(133, 133, 139); // #85858B muted text & icons

// Single brand accent (calibrated studio amber) + restrained semantic roles
pub const DR_AMBER: Color32 = Color32::from_rgb(232, 150, 58); // #E8963A primary accent
pub const DR_ON_AMBER: Color32 = Color32::from_rgb(18, 18, 19); // high-contrast text on amber
pub const DR_RED: Color32 = Color32::from_rgb(229, 72, 77); // #E5484D negative / bypass active
pub const DR_GREEN: Color32 = Color32::from_rgb(76, 195, 138); // #4CC38A positive / signal live
pub const DR_STATUS_OK: Color32 = DR_GREEN;
pub const DR_STATUS_ERR: Color32 = DR_RED;

/// Uniform 1.5px-stroke vector line icons painted directly via `egui::Painter` (zero emojis).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiIcon {
    Undo,
    Redo,
    Reset,
    Folder,
    Sliders,
    Export,
    Camera,
    SplitWipe,
    Eyedropper,
    Power,
    SplitArrows,
}

/// Paint a crisp 1.5px-stroke vector line icon centered inside `rect`.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: UiIcon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.5;
    let stroke = Stroke::new(1.5, color);

    let pt = |nx: f32, ny: f32| Pos2::new(c.x + nx * s, c.y + ny * s);

    match icon {
        UiIcon::Undo => {
            painter.line_segment([pt(-0.65, -0.15), pt(-0.25, -0.55)], stroke);
            painter.line_segment([pt(-0.65, -0.15), pt(-0.25, 0.25)], stroke);
            painter.line_segment([pt(-0.60, -0.15), pt(0.35, -0.15)], stroke);
            painter.line_segment([pt(0.35, -0.15), pt(0.60, 0.10)], stroke);
            painter.line_segment([pt(0.60, 0.10), pt(0.60, 0.35)], stroke);
            painter.line_segment([pt(0.60, 0.35), pt(0.35, 0.55)], stroke);
            painter.line_segment([pt(0.35, 0.55), pt(-0.15, 0.55)], stroke);
        }
        UiIcon::Redo => {
            painter.line_segment([pt(0.65, -0.15), pt(0.25, -0.55)], stroke);
            painter.line_segment([pt(0.65, -0.15), pt(0.25, 0.25)], stroke);
            painter.line_segment([pt(0.60, -0.15), pt(-0.35, -0.15)], stroke);
            painter.line_segment([pt(-0.35, -0.15), pt(-0.60, 0.10)], stroke);
            painter.line_segment([pt(-0.60, 0.10), pt(-0.60, 0.35)], stroke);
            painter.line_segment([pt(-0.60, 0.35), pt(-0.35, 0.55)], stroke);
            painter.line_segment([pt(-0.35, 0.55), pt(0.15, 0.55)], stroke);
        }
        UiIcon::Reset => {
            let r = s * 0.62;
            let steps = 14;
            let start_a = -std::f32::consts::FRAC_PI_4;
            let end_a = std::f32::consts::PI * 1.25;
            let mut prev = Pos2::new(c.x + r * start_a.cos(), c.y + r * start_a.sin());
            for i in 1..=steps {
                let t = i as f32 / steps as f32;
                let a = start_a + (end_a - start_a) * t;
                let curr = Pos2::new(c.x + r * a.cos(), c.y + r * a.sin());
                painter.line_segment([prev, curr], stroke);
                prev = curr;
            }
            let tip = Pos2::new(c.x + r * end_a.cos(), c.y + r * end_a.sin());
            painter.line_segment([tip, tip + Vec2::new(-0.05 * s, -0.45 * s)], stroke);
            painter.line_segment([tip, tip + Vec2::new(0.42 * s, -0.05 * s)], stroke);
        }
        UiIcon::Folder => {
            let pts = [
                pt(-0.72, -0.52),
                pt(-0.18, -0.52),
                pt(0.0, -0.28),
                pt(0.72, -0.28),
                pt(0.72, 0.56),
                pt(-0.72, 0.56),
                pt(-0.72, -0.52),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
        }
        UiIcon::Sliders => {
            for (y, kx) in [(-0.46_f32, -0.22_f32), (0.0, 0.28), (0.46, -0.08)] {
                painter.line_segment([pt(-0.72, y), pt(kx - 0.16, y)], stroke);
                painter.line_segment([pt(kx + 0.16, y), pt(0.72, y)], stroke);
                painter.circle_stroke(pt(kx, y), s * 0.17, stroke);
            }
        }
        UiIcon::Export => {
            painter.line_segment([pt(0.0, 0.22), pt(0.0, -0.64)], stroke);
            painter.line_segment([pt(0.0, -0.64), pt(-0.34, -0.30)], stroke);
            painter.line_segment([pt(0.0, -0.64), pt(0.34, -0.30)], stroke);
            painter.line_segment([pt(-0.68, 0.22), pt(-0.68, 0.62)], stroke);
            painter.line_segment([pt(-0.68, 0.62), pt(0.68, 0.62)], stroke);
            painter.line_segment([pt(0.68, 0.62), pt(0.68, 0.22)], stroke);
        }
        UiIcon::Camera => {
            let body = Rect::from_min_max(pt(-0.72, -0.34), pt(0.72, 0.58));
            painter.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Middle);
            painter.line_segment([pt(-0.32, -0.34), pt(-0.20, -0.58)], stroke);
            painter.line_segment([pt(-0.20, -0.58), pt(0.20, -0.58)], stroke);
            painter.line_segment([pt(0.20, -0.58), pt(0.32, -0.34)], stroke);
            painter.circle_stroke(pt(0.0, 0.12), s * 0.25, stroke);
        }
        UiIcon::SplitWipe => {
            let box_r = Rect::from_min_max(pt(-0.68, -0.52), pt(0.68, 0.52));
            painter.rect_stroke(box_r, CornerRadius::same(2), stroke, StrokeKind::Middle);
            painter.line_segment([pt(0.0, -0.72), pt(0.0, 0.72)], stroke);
        }
        UiIcon::Eyedropper => {
            painter.circle_stroke(c, s * 0.42, stroke);
            painter.line_segment([pt(-0.74, 0.0), pt(-0.28, 0.0)], stroke);
            painter.line_segment([pt(0.28, 0.0), pt(0.74, 0.0)], stroke);
            painter.line_segment([pt(0.0, -0.74), pt(0.0, -0.28)], stroke);
            painter.line_segment([pt(0.0, 0.28), pt(0.0, 0.74)], stroke);
        }
        UiIcon::Power => {
            let r = s * 0.56;
            let steps = 14;
            let start_a = -std::f32::consts::FRAC_PI_4;
            let end_a = std::f32::consts::PI * 1.25;
            let mut prev = Pos2::new(c.x + r * start_a.cos(), c.y + r * start_a.sin());
            for i in 1..=steps {
                let t = i as f32 / steps as f32;
                let a = start_a + (end_a - start_a) * t;
                let curr = Pos2::new(c.x + r * a.cos(), c.y + r * a.sin());
                painter.line_segment([prev, curr], stroke);
                prev = curr;
            }
            painter.line_segment([pt(0.0, -0.72), pt(0.0, -0.05)], stroke);
        }
        UiIcon::SplitArrows => {
            painter.line_segment([pt(-0.22, -0.36), pt(-0.56, 0.0)], stroke);
            painter.line_segment([pt(-0.56, 0.0), pt(-0.22, 0.36)], stroke);
            painter.line_segment([pt(0.22, -0.36), pt(0.56, 0.0)], stroke);
            painter.line_segment([pt(0.56, 0.0), pt(0.22, 0.36)], stroke);
        }
    }
}

/// Draw a subtle 1px top bevel highlight inside dark elevated surfaces (depth without glow).
pub fn paint_top_highlight(painter: &egui::Painter, rect: Rect) {
    if rect.width() > 8.0 {
        painter.line_segment(
            [
                Pos2::new(rect.left() + 2.0, rect.top() + 0.5),
                Pos2::new(rect.right() - 2.0, rect.top() + 0.5),
            ],
            Stroke::new(1.0, DR_TOP_HIGHLIGHT),
        );
    }
}

/// Compact square icon-only button on the 4px grid (`24×24`).
pub fn dr_icon_button(ui: &mut Ui, icon: UiIcon, enabled: bool) -> Response {
    let size = Vec2::splat(24.0);
    let (rect, resp) = ui.allocate_exact_size(
        size,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let painter = ui.painter();

    let bg = if !enabled {
        Color32::TRANSPARENT
    } else if resp.is_pointer_button_down_on() {
        DR_BG_CARD
    } else if resp.hovered() {
        DR_BG_HOVER
    } else {
        Color32::TRANSPARENT
    };

    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(4), bg);
        painter.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0, DR_BORDER_SUBTLE),
            StrokeKind::Inside,
        );
    }

    let fg = if !enabled {
        Color32::from_rgb(70, 70, 76)
    } else if resp.hovered() {
        DR_TEXT
    } else {
        DR_TEXT_SECONDARY
    };

    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(13.0));
    paint_icon(painter, icon_rect, icon, fg);
    resp
}

/// Visual tone for `dr_tool_button`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToolButtonTone {
    Neutral,
    Accent,
    Danger,
}

/// Crisp icon + label button used across toolbars and console actions.
pub fn dr_tool_button(
    ui: &mut Ui,
    icon: UiIcon,
    label: &str,
    tone: ToolButtonTone,
    enabled: bool,
) -> Response {
    let font = FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, DR_TEXT);
    let icon_sz = 13.0;
    let gap = 6.0;
    let pad_x = 10.0;
    let width = pad_x * 2.0 + icon_sz + gap + galley.size().x;
    let height = 24.0;

    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(width.ceil(), height),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let painter = ui.painter();

    let (fill, border, fg, icon_fg, highlight) = if !enabled {
        (
            DR_BG_WELL,
            DR_BORDER_SUBTLE,
            Color32::from_rgb(80, 80, 86),
            Color32::from_rgb(76, 76, 82),
            false,
        )
    } else {
        match tone {
            ToolButtonTone::Accent => {
                let bg = if resp.hovered() {
                    Color32::from_rgb(242, 162, 72)
                } else {
                    DR_AMBER
                };
                (bg, DR_AMBER, DR_ON_AMBER, DR_ON_AMBER, true)
            }
            ToolButtonTone::Danger => {
                let bg = if resp.hovered() {
                    Color32::from_rgb(238, 86, 90)
                } else {
                    DR_RED
                };
                (bg, DR_RED, Color32::WHITE, Color32::WHITE, true)
            }
            ToolButtonTone::Neutral => {
                let bg = if resp.hovered() {
                    DR_BG_HOVER
                } else {
                    DR_BG_CARD
                };
                let fg = if resp.hovered() {
                    DR_TEXT
                } else {
                    DR_TEXT_SECONDARY
                };
                (bg, DR_BORDER_SUBTLE, fg, fg, resp.hovered())
            }
        }
    };

    painter.rect_filled(rect, CornerRadius::same(4), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if highlight {
        paint_top_highlight(painter, rect);
    }

    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.left() + pad_x + icon_sz * 0.5, rect.center().y),
        Vec2::splat(icon_sz),
    );
    paint_icon(painter, icon_rect, icon, icon_fg);

    let text_pos = Pos2::new(
        rect.left() + pad_x + icon_sz + gap,
        rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(text_pos, galley, fg);

    resp
}

/// Configure `egui` visuals on a pure neutral Graphite Dark ramp for color grading.
pub fn apply_resolve_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();
    visuals.panel_fill = DR_BG_PANEL;
    visuals.window_fill = DR_BG_PANEL;
    visuals.extreme_bg_color = DR_BG_WELL;
    visuals.faint_bg_color = DR_BG_HEADER;
    visuals.window_stroke = Stroke::new(1.0, DR_BORDER_SUBTLE);
    visuals.window_corner_radius = CornerRadius::same(8);

    visuals.widgets.noninteractive.bg_fill = DR_BG_PANEL;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, DR_TEXT);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, DR_BORDER_SUBTLE);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(4);

    visuals.widgets.inactive.bg_fill = DR_BG_CARD;
    visuals.widgets.inactive.weak_bg_fill = DR_BG_WELL;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, DR_TEXT);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, DR_BORDER_SUBTLE);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(4);

    visuals.widgets.hovered.bg_fill = DR_BG_HOVER;
    visuals.widgets.hovered.weak_bg_fill = DR_BG_CARD;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.hovered.bg_stroke =
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(237, 237, 237, 42));
    visuals.widgets.hovered.corner_radius = CornerRadius::same(4);

    visuals.widgets.active.bg_fill = DR_AMBER;
    visuals.widgets.active.fg_stroke = Stroke::new(1.2, DR_ON_AMBER);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, DR_AMBER);
    visuals.widgets.active.corner_radius = CornerRadius::same(4);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(232, 150, 58, 64);
    visuals.selection.stroke = Stroke::new(1.0, DR_AMBER);

    ctx.set_visuals(visuals);

    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = Vec2::new(8.0, 4.0);
        style.spacing.button_padding = Vec2::new(8.0, 4.0);
        style.spacing.interact_size.y = 22.0;
    });
}

/// Optional calibrated color-direction gradient bar rendered beneath a Primaries slider.
#[derive(Clone, Copy)]
pub enum SliderCue {
    None,
    Gradient(Color32, Color32),
}

/// Interaction outcome from a grading slider for clean Undo/History grouping.
#[derive(Default, Clone, Copy)]
pub struct SliderResult {
    pub changed: bool,
    pub drag_started: bool,
    pub drag_stopped: bool,
    pub reset_clicked: bool,
}

impl SliderResult {
    pub fn merge(&mut self, other: SliderResult) {
        self.changed |= other.changed;
        self.drag_started |= other.drag_started;
        self.drag_stopped |= other.drag_stopped;
        self.reset_clicked |= other.reset_clicked;
    }
}

/// Compact DaVinci Resolve Primaries adjustment slider with monospace numeric readout,
/// calibrated center zero-tick, double-click reset, and vector reset trigger.
#[allow(clippy::too_many_arguments)]
pub fn dr_slider(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    default_value: f32,
    suffix: &str,
    decimals: usize,
    speed: f64,
    cue: SliderCue,
) -> SliderResult {
    let mut res = SliderResult::default();
    let is_modified = (*value - default_value).abs() > 1e-4;
    let r_min = *range.start();
    let r_max = *range.end();

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;

        ui.horizontal(|ui| {
            let lbl_col = if is_modified {
                DR_TEXT
            } else {
                DR_TEXT_SECONDARY
            };
            let lbl = ui.add(
                egui::Label::new(egui::RichText::new(label).size(11.5).color(lbl_col))
                    .sense(Sense::click()),
            );
            if lbl.double_clicked() && is_modified {
                *value = default_value;
                res.changed = true;
                res.reset_clicked = true;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Vector reset trigger (16x16)
                let (rst_rect, rst_resp) = ui.allocate_exact_size(
                    Vec2::splat(16.0),
                    if is_modified {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                let rst_col = if !is_modified {
                    Color32::from_rgb(56, 56, 62)
                } else if rst_resp.hovered() {
                    DR_AMBER
                } else {
                    DR_TEXT_MUTED
                };
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(rst_rect.center(), Vec2::splat(11.0)),
                    UiIcon::Reset,
                    rst_col,
                );
                if is_modified && rst_resp.on_hover_text("Reset ke 0").clicked() {
                    *value = default_value;
                    res.changed = true;
                    res.reset_clicked = true;
                }

                // Monospace tabular DragValue readout
                let dv = ui
                    .scope(|ui| {
                        ui.style_mut().override_font_id = Some(FontId::monospace(11.0));
                        ui.add(
                            egui::DragValue::new(value)
                                .range(range.clone())
                                .speed(speed)
                                .fixed_decimals(decimals)
                                .suffix(suffix),
                        )
                    })
                    .inner;
                if dv.drag_started() {
                    res.drag_started = true;
                }
                if dv.changed() {
                    res.changed = true;
                }
                if dv.drag_stopped() {
                    res.drag_stopped = true;
                }
            });
        });

        let avail_w = ui.available_width().max(48.0);
        ui.spacing_mut().slider_width = avail_w;
        let s_resp = ui.add(
            egui::Slider::new(value, range)
                .show_value(false)
                .trailing_fill(false),
        );

        // Signature detail: precision 1px zero-calibration tick on the slider track
        if r_min < default_value && default_value < r_max {
            let t = (default_value - r_min) / (r_max - r_min);
            let tick_x = egui::lerp((s_resp.rect.left() + 8.0)..=(s_resp.rect.right() - 8.0), t);
            let tick_col = if is_modified {
                Color32::from_rgba_unmultiplied(232, 150, 58, 130)
            } else {
                Color32::from_rgba_unmultiplied(237, 237, 237, 56)
            };
            ui.painter().line_segment(
                [
                    Pos2::new(tick_x, s_resp.rect.center().y - 5.0),
                    Pos2::new(tick_x, s_resp.rect.center().y + 5.0),
                ],
                Stroke::new(1.0, tick_col),
            );
        }

        if s_resp.drag_started() {
            res.drag_started = true;
        }
        if s_resp.changed() {
            res.changed = true;
        }
        if s_resp.drag_stopped() {
            res.drag_stopped = true;
        }
        if s_resp.double_clicked() && is_modified {
            *value = default_value;
            res.changed = true;
            res.reset_clicked = true;
        }

        if let SliderCue::Gradient(left_col, right_col) = cue {
            let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, 2.0), Sense::hover());
            let mut mesh = egui::Mesh::default();
            let uv = Pos2::ZERO;
            mesh.vertices.push(egui::epaint::Vertex {
                pos: bar_rect.left_top(),
                uv,
                color: left_col,
            });
            mesh.vertices.push(egui::epaint::Vertex {
                pos: bar_rect.right_top(),
                uv,
                color: right_col,
            });
            mesh.vertices.push(egui::epaint::Vertex {
                pos: bar_rect.right_bottom(),
                uv,
                color: right_col,
            });
            mesh.vertices.push(egui::epaint::Vertex {
                pos: bar_rect.left_bottom(),
                uv,
                color: left_col,
            });
            mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
            ui.painter().add(egui::Shape::mesh(mesh));
        }
    });

    ui.add_space(4.0);
    res
}

/// Resolve-style compact panel tab bar (e.g. `Parade | Histogram | Clip info`).
pub fn dr_tab_strip<T: Copy + PartialEq>(ui: &mut Ui, tabs: &[(&str, T)], active: &mut T) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for &(label, id) in tabs {
            let is_active = *active == id;
            let text = egui::RichText::new(label)
                .size(11.5)
                .color(if is_active { DR_TEXT } else { DR_TEXT_MUTED });

            let btn = egui::Button::new(text)
                .fill(if is_active {
                    DR_BG_CARD
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(if is_active {
                    Stroke::new(1.0, DR_BORDER_SUBTLE)
                } else {
                    Stroke::NONE
                })
                .corner_radius(CornerRadius::same(4))
                .min_size(Vec2::new(0.0, 24.0));

            let resp = ui.add(btn);
            if is_active {
                let r = resp.rect;
                ui.painter().line_segment(
                    [
                        Pos2::new(r.left() + 6.0, r.bottom() - 1.0),
                        Pos2::new(r.right() - 6.0, r.bottom() - 1.0),
                    ],
                    Stroke::new(2.0, DR_AMBER),
                );
            }
            if resp.clicked() {
                *active = id;
            }
        }
    });
}

/// Identifies the 5 interactive serial nodes in the DaVinci Resolve Node Graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GradeNode {
    WhiteBalance,
    ToneLight,
    ColorWheels,
    ColorPresence,
    ToneCurves,
}

/// Renders an interactive DaVinci Resolve Serial Node Graph:
/// `Source in -> [01 White balance] -> [02 Tone & light] -> [03 Color wheels] -> [04 Color & presence] -> Output`
/// Clicking a node selects it; clicking its `01`..`04` badge toggles bypass live on GPU.
pub fn draw_dr_node_graph(
    ui: &mut Ui,
    vis: &mut LayerVisibility,
    selected: &mut GradeNode,
    params: &GradeParams,
) {
    let avail = ui.available_size();
    let desired = Vec2::new(avail.x.max(200.0), avail.y.max(276.0));
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());

    let painter = ui.painter_at(rect);

    // Recessed dark node-graph well with calibrated 16px dot matrix
    painter.rect_filled(rect, CornerRadius::same(6), DR_BG_WELL);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, DR_BORDER_SUBTLE),
        StrokeKind::Inside,
    );

    let step = 16.0;
    let dot_col = Color32::from_rgba_unmultiplied(237, 237, 237, 14);
    let mut gx = rect.left() + 12.0;
    while gx < rect.right() - 8.0 {
        let mut gy = rect.top() + 12.0;
        while gy < rect.bottom() - 8.0 {
            painter.circle_filled(Pos2::new(gx, gy), 0.85, dot_col);
            gy += step;
        }
        gx += step;
    }

    let wb_mod = params.temperature.abs() > 1e-4 || params.tint.abs() > 1e-4;
    let tone_mod = params.exposure.abs() > 1e-4
        || params.contrast.abs() > 1e-4
        || params.highlights.abs() > 1e-4
        || params.shadows.abs() > 1e-4
        || params.whites.abs() > 1e-4
        || params.blacks.abs() > 1e-4;
    let wheel_mod = params.has_wheel_grade();
    let col_mod = params.vibrance.abs() > 1e-4 || params.saturation.abs() > 1e-4;
    let curve_mod = params.has_curves_grade();

    let center_x = rect.center().x;
    let node_w = (rect.width() - 40.0).clamp(156.0, 212.0);
    let node_h = 40.0;
    let gap_y = 11.0;
    let total_h = 5.0 * node_h + 4.0 * gap_y;
    let start_y = (rect.center().y - total_h * 0.5).max(rect.top() + 24.0);

    let node_specs = [
        (
            GradeNode::WhiteBalance,
            "01",
            "White balance",
            "Temp / Tint",
            wb_mod,
            vis.white_balance,
        ),
        (
            GradeNode::ToneLight,
            "02",
            "Tone & light",
            "Exp / Con / Hi / Sh",
            tone_mod,
            vis.tone_light,
        ),
        (
            GradeNode::ColorWheels,
            "03",
            "Color wheels",
            "Lift / Gam / Gain / Off",
            wheel_mod,
            vis.color_wheels,
        ),
        (
            GradeNode::ColorPresence,
            "04",
            "Color & presence",
            "Vib / Sat",
            col_mod,
            vis.color_presence,
        ),
        (
            GradeNode::ToneCurves,
            "05",
            "Tone curves",
            "Y / R / G / B",
            curve_mod,
            vis.curves,
        ),
    ];

    let node_rects: Vec<Rect> = (0..5)
        .map(|i| {
            let y = start_y + i as f32 * (node_h + gap_y);
            Rect::from_min_size(
                Pos2::new(center_x - node_w * 0.5, y),
                Vec2::new(node_w, node_h),
            )
        })
        .collect();

    // Restrained signal wire (subtle green-tinted instrument trace)
    let wire_col = Color32::from_rgba_unmultiplied(76, 195, 138, 130);
    let in_y = (start_y - 13.0).max(rect.top() + 9.0);
    painter.circle_filled(Pos2::new(center_x, in_y), 2.6, DR_GREEN);
    painter.text(
        Pos2::new(center_x + 12.0, in_y),
        egui::Align2::LEFT_CENTER,
        "Source in",
        FontId::monospace(10.0),
        DR_TEXT_MUTED,
    );
    painter.line_segment(
        [
            Pos2::new(center_x, in_y + 3.0),
            Pos2::new(center_x, node_rects[0].top()),
        ],
        Stroke::new(1.5, wire_col),
    );

    for i in 0..4 {
        let p0 = Pos2::new(center_x, node_rects[i].bottom());
        let p1 = Pos2::new(center_x, node_rects[i + 1].top());
        painter.line_segment([p0, p1], Stroke::new(1.5, wire_col));
        let mid_y = 0.5 * (p0.y + p1.y);
        painter.line_segment(
            [
                Pos2::new(center_x - 2.6, mid_y - 2.2),
                Pos2::new(center_x, mid_y + 1.2),
            ],
            Stroke::new(1.4, wire_col),
        );
        painter.line_segment(
            [
                Pos2::new(center_x + 2.6, mid_y - 2.2),
                Pos2::new(center_x, mid_y + 1.2),
            ],
            Stroke::new(1.4, wire_col),
        );
    }

    let out_y = (node_rects[4].bottom() + 13.0).min(rect.bottom() - 9.0);
    painter.line_segment(
        [
            Pos2::new(center_x, node_rects[4].bottom()),
            Pos2::new(center_x, out_y - 3.0),
        ],
        Stroke::new(1.5, wire_col),
    );
    painter.circle_filled(Pos2::new(center_x, out_y), 2.8, DR_GREEN);
    painter.text(
        Pos2::new(center_x + 12.0, out_y),
        egui::Align2::LEFT_CENTER,
        "Output",
        FontId::monospace(10.0),
        DR_TEXT_MUTED,
    );

    for (idx, (node_id, num, title, sub, modified, enabled)) in node_specs.into_iter().enumerate() {
        let nrect = node_rects[idx];
        let is_sel = *selected == node_id;

        let badge_rect = Rect::from_min_size(
            Pos2::new(nrect.left() + 8.0, nrect.top() + 7.0),
            Vec2::new(24.0, 18.0),
        );

        let badge_resp = ui.interact(
            badge_rect,
            ui.scope_id().with(("node_bypass", idx)),
            Sense::click(),
        );
        let body_resp = ui.interact(
            nrect,
            ui.scope_id().with(("node_body", idx)),
            Sense::click(),
        );

        if badge_resp.clicked() {
            match node_id {
                GradeNode::WhiteBalance => vis.white_balance = !vis.white_balance,
                GradeNode::ToneLight => vis.tone_light = !vis.tone_light,
                GradeNode::ColorWheels => vis.color_wheels = !vis.color_wheels,
                GradeNode::ColorPresence => vis.color_presence = !vis.color_presence,
                GradeNode::ToneCurves => vis.curves = !vis.curves,
            }
        } else if body_resp.clicked() {
            *selected = node_id;
        }

        let enabled_now = match node_id {
            GradeNode::WhiteBalance => vis.white_balance,
            GradeNode::ToneLight => vis.tone_light,
            GradeNode::ColorWheels => vis.color_wheels,
            GradeNode::ColorPresence => vis.color_presence,
            GradeNode::ToneCurves => vis.curves,
        };
        let _ = enabled;

        let card_fill = if enabled_now {
            if is_sel { DR_BG_CARD } else { DR_BG_PANEL }
        } else {
            DR_BG_WELL
        };
        let border_col = if is_sel {
            DR_AMBER
        } else if body_resp.hovered() {
            Color32::from_rgba_unmultiplied(237, 237, 237, 50)
        } else {
            DR_BORDER_SUBTLE
        };

        painter.rect_filled(nrect, CornerRadius::same(6), card_fill);
        painter.rect_stroke(
            nrect,
            CornerRadius::same(6),
            Stroke::new(if is_sel { 1.5 } else { 1.0 }, border_col),
            StrokeKind::Inside,
        );
        if is_sel && enabled_now {
            paint_top_highlight(&painter, nrect);
        }

        // Input & output signal ports
        let port_col = if enabled_now {
            DR_GREEN
        } else {
            Color32::from_rgb(76, 76, 82)
        };
        painter.circle_filled(Pos2::new(center_x, nrect.top()), 2.3, port_col);
        painter.circle_filled(Pos2::new(center_x, nrect.bottom()), 2.3, port_col);

        // Node bypass number badge ("01", "02", "03", "04")
        let badge_bg = if !enabled_now {
            DR_BG_PANEL
        } else if modified {
            DR_AMBER
        } else {
            DR_BG_HOVER
        };
        let badge_fg = if !enabled_now {
            DR_TEXT_MUTED
        } else if modified {
            DR_ON_AMBER
        } else {
            DR_TEXT
        };
        painter.rect_filled(badge_rect, CornerRadius::same(4), badge_bg);
        if !enabled_now || !modified {
            painter.rect_stroke(
                badge_rect,
                CornerRadius::same(4),
                Stroke::new(1.0, DR_BORDER_SUBTLE),
                StrokeKind::Inside,
            );
        }
        painter.text(
            badge_rect.center(),
            egui::Align2::CENTER_CENTER,
            num,
            FontId::monospace(10.0),
            badge_fg,
        );

        // Quiet right-edge status indicator dot (only when modified or bypassed)
        if !enabled_now || modified {
            let dot_c = if !enabled_now { DR_RED } else { DR_AMBER };
            painter.circle_filled(Pos2::new(nrect.right() - 10.0, nrect.top() + 15.0), 2.5, dot_c);
        }

        let tx = nrect.left() + 38.0;
        painter.text(
            Pos2::new(tx, nrect.top() + 13.5),
            egui::Align2::LEFT_CENTER,
            title,
            FontId::proportional(11.5),
            if enabled_now { DR_TEXT } else { DR_TEXT_MUTED },
        );
        painter.text(
            Pos2::new(tx, nrect.top() + 28.0),
            egui::Align2::LEFT_CENTER,
            if !enabled_now {
                "Bypassed"
            } else if modified {
                "Graded"
            } else {
                sub
            },
            FontId::proportional(10.0),
            if !enabled_now {
                DR_RED
            } else if modified {
                DR_AMBER
            } else {
                DR_TEXT_MUTED
            },
        );

        badge_resp.on_hover_text("Klik nomor node untuk bypass atau aktifkan");
    }
}

/// Interactive DaVinci Resolve-style Primaries Color Wheel (2D Chroma Trackball + Master Luminance Wheel).
/// Uses calibrated studio Graphite Dark surfaces with exact hue orientation matching `wheel_xy_to_rgb_delta`
/// (`+y` up = Red 0 deg, clockwise through Yellow, Green, Cyan, Blue, Magenta).
pub fn draw_color_wheel(ui: &mut Ui, title: &str, wheel: &mut ColorWheel) -> SliderResult {
    let mut res = SliderResult::default();
    let is_modified = !wheel.is_neutral();
    let chroma_modified = wheel.x.abs() > 1e-4 || wheel.y.abs() > 1e-4;
    let luma_modified = wheel.luma.abs() > 1e-4;

    egui::Frame::NONE
        .fill(DR_BG_WELL)
        .stroke(Stroke::new(
            1.0,
            if is_modified {
                Color32::from_rgba_unmultiplied(232, 150, 58, 110)
            } else {
                DR_BORDER_SUBTLE
            },
        ))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;

            // Header row: Wheel title + Y luma readout + vector reset button
            ui.horizontal(|ui| {
                let lbl = ui.add(
                    egui::Label::new(
                        egui::RichText::new(title)
                            .size(11.5)
                            .color(if is_modified { DR_TEXT } else { DR_TEXT_SECONDARY }),
                    )
                    .sense(Sense::click()),
                );
                if lbl.double_clicked() && is_modified {
                    *wheel = ColorWheel::neutral();
                    res.changed = true;
                    res.reset_clicked = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (rst_rect, rst_resp) = ui.allocate_exact_size(
                        Vec2::splat(16.0),
                        if is_modified {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    let rst_col = if !is_modified {
                        Color32::from_rgb(56, 56, 62)
                    } else if rst_resp.hovered() {
                        DR_AMBER
                    } else {
                        DR_TEXT_MUTED
                    };
                    paint_icon(
                        ui.painter(),
                        Rect::from_center_size(rst_rect.center(), Vec2::splat(11.0)),
                        UiIcon::Reset,
                        rst_col,
                    );
                    if is_modified && rst_resp.on_hover_text("Reset wheel ke netral").clicked() {
                        *wheel = ColorWheel::neutral();
                        res.changed = true;
                        res.reset_clicked = true;
                    }

                    ui.label(
                        egui::RichText::new(format!("Y {:+.2}", wheel.luma))
                            .monospace()
                            .size(10.0)
                            .color(if luma_modified {
                                DR_AMBER
                            } else {
                                DR_TEXT_MUTED
                            }),
                    );
                });
            });

            // Circular 2D Chroma Wheel
            let avail_w = ui.available_width();
            let wheel_dia = (avail_w - 8.0).clamp(84.0, 108.0);
            ui.vertical_centered(|ui| {
                let (w_rect, w_resp) =
                    ui.allocate_exact_size(Vec2::splat(wheel_dia), Sense::click_and_drag());
                let center = w_rect.center();
                let outer_r = wheel_dia * 0.5 - 2.0;
                let ring_w = 4.5;
                let inner_r = (outer_r - ring_w - 2.0).max(16.0);

                // Interaction: DaVinci-style relative trackball drag (Shift = 0.25x fine precision)
                if w_resp.drag_started() {
                    res.drag_started = true;
                }
                if w_resp.dragged() {
                    let delta = w_resp.drag_delta();
                    if delta != Vec2::ZERO {
                        let fine = ui.input(|i| i.modifiers.shift);
                        let scale = if fine { 0.25 } else { 0.85 } / inner_r;
                        let mut nx = wheel.x + delta.x * scale;
                        let mut ny = wheel.y - delta.y * scale;
                        let mag = (nx * nx + ny * ny).sqrt();
                        if mag > 1.0 {
                            nx /= mag;
                            ny /= mag;
                        }
                        if (nx - wheel.x).abs() > 1e-5 || (ny - wheel.y).abs() > 1e-5 {
                            wheel.x = nx;
                            wheel.y = ny;
                            res.changed = true;
                        }
                    }
                }
                if w_resp.drag_stopped() {
                    res.drag_stopped = true;
                }
                if w_resp.double_clicked() && chroma_modified {
                    wheel.x = 0.0;
                    wheel.y = 0.0;
                    res.changed = true;
                    res.reset_clicked = true;
                }

                let painter = ui.painter_at(w_rect.expand(4.0));

                // Matte dark interior
                painter.circle_filled(center, outer_r, DR_BG_VIEWER);

                // Subtle chroma tint glow inside wheel when shifted off neutral
                let cur_mag = (wheel.x * wheel.x + wheel.y * wheel.y).sqrt().clamp(0.0, 1.0);
                let puck_pos = Pos2::new(
                    center.x + wheel.x * inner_r,
                    center.y - wheel.y * inner_r,
                );
                let puck_hue_col = if cur_mag > 1e-4 {
                    let hue = (90.0 - wheel.y.atan2(wheel.x).to_degrees()).rem_euclid(360.0);
                    let rgb = hsv_to_rgb(hue, 0.85, 0.92);
                    Color32::from_rgb(
                        (rgb[0] * 255.0) as u8,
                        (rgb[1] * 255.0) as u8,
                        (rgb[2] * 255.0) as u8,
                    )
                } else {
                    DR_TEXT_SECONDARY
                };
                if cur_mag > 1e-3 {
                    let halo_alpha = (cur_mag * 28.0).clamp(4.0, 28.0) as u8;
                    painter.circle_filled(
                        puck_pos,
                        inner_r * 0.45,
                        Color32::from_rgba_unmultiplied(
                            puck_hue_col.r(),
                            puck_hue_col.g(),
                            puck_hue_col.b(),
                            halo_alpha,
                        ),
                    );
                }

                // Calibrated 60-segment studio spectrum ring (hue 0 deg = Red at top, clockwise)
                let segs = 60;
                let ring_r = outer_r - ring_w * 0.5;
                for i in 0..segs {
                    let a0 = (i as f32 / segs as f32) * std::f32::consts::TAU;
                    let a1 = ((i + 1) as f32 / segs as f32) * std::f32::consts::TAU;
                    let hue_deg = ((i as f32 + 0.5) / segs as f32) * 360.0;
                    let rgb = hsv_to_rgb(hue_deg, 0.82, 0.80);
                    let col = Color32::from_rgb(
                        (rgb[0] * 255.0) as u8,
                        (rgb[1] * 255.0) as u8,
                        (rgb[2] * 255.0) as u8,
                    );
                    let p0 = Pos2::new(center.x + ring_r * a0.sin(), center.y - ring_r * a0.cos());
                    let p1 = Pos2::new(center.x + ring_r * a1.sin(), center.y - ring_r * a1.cos());
                    painter.line_segment([p0, p1], Stroke::new(ring_w, col));
                }

                // Inner ring hairline + 50% calibration circle + center crosshair
                painter.circle_stroke(
                    center,
                    inner_r + 1.0,
                    Stroke::new(1.0, DR_BORDER_DARK),
                );
                let guide_col = Color32::from_rgba_unmultiplied(237, 237, 237, 22);
                painter.circle_stroke(center, inner_r * 0.5, Stroke::new(1.0, guide_col));
                painter.line_segment(
                    [
                        Pos2::new(center.x - inner_r + 2.0, center.y),
                        Pos2::new(center.x + inner_r - 2.0, center.y),
                    ],
                    Stroke::new(1.0, guide_col),
                );
                painter.line_segment(
                    [
                        Pos2::new(center.x, center.y - inner_r + 2.0),
                        Pos2::new(center.x, center.y + inner_r - 2.0),
                    ],
                    Stroke::new(1.0, guide_col),
                );
                painter.circle_filled(center, 1.8, Color32::from_rgba_unmultiplied(237, 237, 237, 64));

                // Vector trace + draggable reticle puck
                if cur_mag > 1e-4 {
                    painter.line_segment(
                        [center, puck_pos],
                        Stroke::new(
                            1.25,
                            Color32::from_rgba_unmultiplied(
                                puck_hue_col.r(),
                                puck_hue_col.g(),
                                puck_hue_col.b(),
                                180,
                            ),
                        ),
                    );
                }
                let puck_stroke = if w_resp.dragged() {
                    DR_AMBER
                } else if chroma_modified {
                    DR_TEXT
                } else {
                    DR_TEXT_SECONDARY
                };
                painter.circle_filled(
                    puck_pos,
                    5.0,
                    if chroma_modified {
                        puck_hue_col
                    } else {
                        DR_BG_CARD
                    },
                );
                painter.circle_stroke(puck_pos, 5.0, Stroke::new(1.5, puck_stroke));

                w_resp.on_hover_text(
                    "Drag untuk geser warna (Shift = presisi halus · Double-click = reset chroma)",
                );
            });

            // DaVinci-style Horizontal Master Luminance Wheel strip
            let luma_w = ui.available_width().max(64.0);
            let (l_rect, l_resp) =
                ui.allocate_exact_size(Vec2::new(luma_w, 18.0), Sense::click_and_drag());
            if l_resp.drag_started() {
                res.drag_started = true;
            }
            if l_resp.dragged() {
                let dx = l_resp.drag_delta().x;
                if dx.abs() > 0.0 {
                    let fine = ui.input(|i| i.modifiers.shift);
                    let speed = if fine { 0.0012 } else { 0.0045 };
                    let next = (wheel.luma + dx * speed).clamp(-1.0, 1.0);
                    if (next - wheel.luma).abs() > 1e-5 {
                        wheel.luma = next;
                        res.changed = true;
                    }
                }
            }
            if l_resp.drag_stopped() {
                res.drag_stopped = true;
            }
            if l_resp.double_clicked() && luma_modified {
                wheel.luma = 0.0;
                res.changed = true;
                res.reset_clicked = true;
            }

            let lp = ui.painter_at(l_rect);
            lp.rect_filled(l_rect, CornerRadius::same(3), DR_BG_VIEWER);

            // Active luma fill bar from center
            let mid_x = l_rect.center().x;
            if luma_modified {
                let half_w = (l_rect.width() * 0.5 - 3.0).max(2.0);
                let end_x = mid_x + wheel.luma * half_w;
                let fill_rect = Rect::from_min_max(
                    Pos2::new(mid_x.min(end_x), l_rect.top() + 2.0),
                    Pos2::new(mid_x.max(end_x), l_rect.bottom() - 2.0),
                );
                lp.rect_filled(
                    fill_rect,
                    CornerRadius::same(2),
                    Color32::from_rgba_unmultiplied(232, 150, 58, 52),
                );
            }

            // Scrolling rotary knurl ticks (DaVinci master wheel feel)
            let tick_spacing = 7.0;
            let phase = (wheel.luma * 96.0).rem_euclid(tick_spacing);
            let mut tx = l_rect.left() + 4.0 + phase;
            while tx < l_rect.right() - 4.0 {
                let edge_dist = ((tx - mid_x).abs() / (l_rect.width() * 0.5)).clamp(0.0, 1.0);
                let alpha = ((1.0 - edge_dist * 0.65) * 70.0) as u8;
                lp.line_segment(
                    [Pos2::new(tx, l_rect.top() + 4.0), Pos2::new(tx, l_rect.bottom() - 4.0)],
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(237, 237, 237, alpha)),
                );
                tx += tick_spacing;
            }

            // Center 1px zero-calibration tick
            lp.line_segment(
                [Pos2::new(mid_x, l_rect.top() + 2.0), Pos2::new(mid_x, l_rect.bottom() - 2.0)],
                Stroke::new(
                    1.5,
                    if luma_modified || l_resp.dragged() {
                        DR_AMBER
                    } else {
                        Color32::from_rgba_unmultiplied(237, 237, 237, 110)
                    },
                ),
            );
            lp.rect_stroke(
                l_rect,
                CornerRadius::same(3),
                Stroke::new(
                    1.0,
                    if l_resp.dragged() || l_resp.hovered() {
                        DR_AMBER
                    } else {
                        DR_BORDER_SUBTLE
                    },
                ),
                StrokeKind::Inside,
            );
            l_resp.on_hover_text(
                "Master Luminance Wheel: drag kiri/kanan (Shift = halus · Double-click = reset Y)",
            );

            // Compact RGB delta readout (3 aligned columns, zero overflow)
            let rgb = wheel_xy_to_rgb_delta(wheel.x, wheel.y);
            ui.columns(3, |cols| {
                let chans = [
                    ("R", rgb[0], Color32::from_rgb(220, 110, 110)),
                    ("G", rgb[1], Color32::from_rgb(106, 206, 146)),
                    ("B", rgb[2], Color32::from_rgb(112, 168, 232)),
                ];
                for (i, (tag, val, tint)) in chans.into_iter().enumerate() {
                    cols[i].vertical_centered(|ui| {
                        let active = val.abs() > 1e-3;
                        ui.label(
                            egui::RichText::new(format!("{tag} {val:+.2}"))
                                .monospace()
                                .size(9.5)
                                .color(if active { tint } else { DR_TEXT_MUTED }),
                        );
                    });
                }
            });
        });

    res
}

/// Interactive DaVinci Resolve-style Custom Tone Curve editor (Master Y + R / G / B monotone spline).
/// Displays live histogram backdrop, ghost outlines for other modified channels, click-to-add,
/// drag (`Shift` = fine 0.25x precision), and right-click / double-click to remove or reset points.
pub fn draw_tone_curve_editor(
    ui: &mut Ui,
    active_ch: CurveChannelId,
    curves: &mut ToneCurves,
    dragging_pt: &mut Option<usize>,
    hist: &HistogramData,
) -> SliderResult {
    let mut res = SliderResult::default();
    let avail = ui.available_size();
    let w = avail.x.max(220.0);
    let h = avail.y.clamp(160.0, 212.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click_and_drag());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, CornerRadius::same(6), DR_BG_VIEWER);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, DR_BORDER_SUBTLE),
        StrokeKind::Inside,
    );

    let plot = rect.shrink2(Vec2::new(12.0, 10.0));
    if !plot.is_positive() {
        return res;
    }

    let to_screen = |x: f32, y: f32| -> Pos2 {
        Pos2::new(
            plot.left() + x.clamp(0.0, 1.0) * plot.width(),
            plot.bottom() - y.clamp(0.0, 1.0) * plot.height(),
        )
    };
    let from_screen = |pos: Pos2| -> (f32, f32) {
        let x = ((pos.x - plot.left()) / plot.width().max(1.0)).clamp(0.0, 1.0);
        let y = ((plot.bottom() - pos.y) / plot.height().max(1.0)).clamp(0.0, 1.0);
        (x, y)
    };

    // Subtle live histogram silhouette behind the curve grid
    let (hist_bins, hist_tint) = match active_ch {
        CurveChannelId::Master => (&hist.luma, (220u8, 220u8, 226u8)),
        CurveChannelId::Red => (&hist.r, (232u8, 86u8, 82u8)),
        CurveChannelId::Green => (&hist.g, (82u8, 198u8, 128u8)),
        CurveChannelId::Blue => (&hist.b, (88u8, 152u8, 232u8)),
    };
    let hist_fill = Color32::from_rgba_unmultiplied(hist_tint.0, hist_tint.1, hist_tint.2, 28);
    let max_c = hist.max_count.max(1) as f32;
    let bin_w = plot.width() / 64.0;
    for b in 0..64 {
        let mut acc = 0u32;
        for k in 0..4 {
            acc = acc.max(hist_bins[b * 4 + k]);
        }
        let norm = (acc as f32 / max_c).clamp(0.0, 1.0).powf(0.65);
        if norm > 0.01 {
            let bh = norm * plot.height() * 0.88;
            let bx = plot.left() + b as f32 * bin_w;
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(bx, plot.bottom() - bh),
                    Pos2::new(bx + bin_w + 0.5, plot.bottom()),
                ),
                CornerRadius::ZERO,
                hist_fill,
            );
        }
    }

    // 4x4 calibrated 25% grid + subtle identity diagonal
    let grid_col = Color32::from_rgba_unmultiplied(237, 237, 237, 18);
    for i in 1..4 {
        let f = i as f32 * 0.25;
        let gx = plot.left() + f * plot.width();
        let gy = plot.top() + f * plot.height();
        painter.line_segment([Pos2::new(gx, plot.top()), Pos2::new(gx, plot.bottom())], Stroke::new(1.0, grid_col));
        painter.line_segment([Pos2::new(plot.left(), gy), Pos2::new(plot.right(), gy)], Stroke::new(1.0, grid_col));
    }
    painter.rect_stroke(plot, CornerRadius::ZERO, Stroke::new(1.0, Color32::from_rgba_unmultiplied(237, 237, 237, 24)), StrokeKind::Inside);
    painter.line_segment(
        [to_screen(0.0, 0.0), to_screen(1.0, 1.0)],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(237, 237, 237, 28)),
    );

    let ch_color = |id: CurveChannelId| -> Color32 {
        match id {
            CurveChannelId::Master => DR_TEXT,
            CurveChannelId::Red => Color32::from_rgb(235, 92, 86),
            CurveChannelId::Green => Color32::from_rgb(88, 206, 134),
            CurveChannelId::Blue => Color32::from_rgb(96, 162, 238),
        }
    };

    // Ghost splines for other modified channels
    for id in [
        CurveChannelId::Master,
        CurveChannelId::Red,
        CurveChannelId::Green,
        CurveChannelId::Blue,
    ] {
        if id == active_ch {
            continue;
        }
        let ch = curves.channel(id);
        if ch.is_linear() {
            continue;
        }
        let c = ch_color(id);
        let ghost = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 68);
        let mut pts = Vec::with_capacity(65);
        for i in 0..=64 {
            let x = i as f32 / 64.0;
            pts.push(to_screen(x, ch.evaluate(x)));
        }
        painter.add(egui::Shape::line(pts, Stroke::new(1.2, ghost)));
    }

    // Interaction on the active channel
    let active = curves.channel_mut(active_ch);
    let pointer_pos = ui.input(|i| i.pointer.interact_pos());

    let find_near_pt = |ch: &crate::grading::CurveChannel, pos: Pos2, radius: f32| -> Option<usize> {
        let mut best: Option<(usize, f32)> = None;
        for (idx, &[px, py]) in ch.points().iter().enumerate() {
            let d = to_screen(px, py).distance(pos);
            if d <= radius && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((idx, d));
            }
        }
        best.map(|(i, _)| i)
    };

    if resp.drag_started() {
        if let Some(pos) = pointer_pos {
            if let Some(idx) = find_near_pt(active, pos, 13.0) {
                *dragging_pt = Some(idx);
                res.drag_started = true;
            } else if plot.expand(6.0).contains(pos) {
                let (cx, cy) = from_screen(pos);
                if let Some(new_idx) = active.add_point(cx, cy) {
                    *dragging_pt = Some(new_idx);
                    res.drag_started = true;
                    res.changed = true;
                }
            }
        }
    }

    if resp.dragged() {
        if let Some(idx) = *dragging_pt {
            let fine = ui.input(|i| i.modifiers.shift);
            if fine {
                let delta = resp.drag_delta();
                if delta != Vec2::ZERO && idx < active.points().len() {
                    let cur = active.points()[idx];
                    let nx = cur[0] + (delta.x / plot.width().max(1.0)) * 0.25;
                    let ny = cur[1] - (delta.y / plot.height().max(1.0)) * 0.25;
                    active.move_point(idx, nx, ny);
                    res.changed = true;
                }
            } else if let Some(pos) = pointer_pos {
                let (cx, cy) = from_screen(pos);
                let prev = active.points().get(idx).copied();
                active.move_point(idx, cx, cy);
                if active.points().get(idx).copied() != prev {
                    res.changed = true;
                }
            }
        }
    }

    if resp.drag_stopped() && dragging_pt.take().is_some() {
        res.drag_stopped = true;
    }

    // Single click on empty curve adds a point cleanly without requiring drag
    if resp.clicked() && dragging_pt.is_none() {
        if let Some(pos) = pointer_pos {
            if find_near_pt(active, pos, 13.0).is_none() && plot.expand(4.0).contains(pos) {
                let (cx, cy) = from_screen(pos);
                if active.add_point(cx, cy).is_some() {
                    res.changed = true;
                }
            }
        }
    }

    // Right-click or double-click removes interior point (or resets endpoint)
    if resp.secondary_clicked() || resp.double_clicked() {
        if let Some(pos) = pointer_pos {
            if let Some(idx) = find_near_pt(active, pos, 14.0) {
                let n = active.points().len();
                if idx == 0 {
                    if active.points()[0][1].abs() > 1e-4 {
                        active.move_point(0, 0.0, 0.0);
                        res.changed = true;
                        res.reset_clicked = true;
                    }
                } else if idx == n - 1 {
                    if (active.points()[idx][1] - 1.0).abs() > 1e-4 {
                        active.move_point(idx, 1.0, 1.0);
                        res.changed = true;
                        res.reset_clicked = true;
                    }
                } else if active.remove_point(idx) {
                    *dragging_pt = None;
                    res.changed = true;
                    res.reset_clicked = true;
                }
            }
        }
    }

    // Paint active spline curve (80 smooth segments)
    let active_col = ch_color(active_ch);
    let mut curve_pts = Vec::with_capacity(81);
    for i in 0..=80 {
        let x = i as f32 / 80.0;
        curve_pts.push(to_screen(x, active.evaluate(x)));
    }
    painter.add(egui::Shape::line(curve_pts, Stroke::new(2.0, active_col)));

    // Paint control points + active coordinate readout
    let hovered_idx = if dragging_pt.is_some() {
        *dragging_pt
    } else if resp.hovered() {
        pointer_pos.and_then(|pos| find_near_pt(active, pos, 12.0))
    } else {
        None
    };

    for (idx, &[px, py]) in active.points().iter().enumerate() {
        let sp = to_screen(px, py);
        let is_hot = hovered_idx == Some(idx);
        let r = if is_hot { 5.2 } else { 4.2 };
        painter.circle_filled(sp, r, DR_BG_VIEWER);
        painter.circle_stroke(
            sp,
            r,
            Stroke::new(1.6, if is_hot { DR_AMBER } else { active_col }),
        );
    }

    if let Some(idx) = hovered_idx {
        if let Some(&[px, py]) = active.points().get(idx) {
            let badge_pos = Pos2::new(plot.left() + 6.0, plot.top() + 6.0);
            painter.text(
                badge_pos,
                egui::Align2::LEFT_TOP,
                format!("In {:3.0}% -> Out {:3.0}%", px * 100.0, py * 100.0),
                FontId::monospace(10.0),
                DR_AMBER,
            );
        }
    }

    resp.on_hover_text(
        "Klik untuk tambah titik · Drag untuk ubah (Shift = halus) · Klik kanan / double-click untuk hapus",
    );

    res
}

/// Live DaVinci Resolve **BT.709 Vectorscope** with Skin Tone I-line and 6 SMPTE 75% color targets.
pub fn draw_dr_vectorscope(ui: &mut Ui, vs: &VectorscopeData) {
    let avail = ui.available_size();
    let w = avail.x.max(192.0);
    let h = avail.y.clamp(140.0, 224.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, CornerRadius::same(6), DR_BG_VIEWER);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, DR_BORDER_SUBTLE),
        StrokeKind::Inside,
    );

    let center = rect.center();
    let radius = (rect.width().min(rect.height()) * 0.5 - 12.0).max(40.0);

    // Calibrated graticule rings (100% outer, 75% broadcast safe, 25% inner) + crosshair
    let graticule = Color32::from_rgba_unmultiplied(237, 237, 237, 26);
    let graticule_dim = Color32::from_rgba_unmultiplied(237, 237, 237, 15);
    painter.circle_stroke(center, radius, Stroke::new(1.0, graticule));
    painter.circle_stroke(center, radius * 0.75, Stroke::new(1.0, graticule_dim));
    painter.circle_stroke(center, radius * 0.25, Stroke::new(1.0, graticule_dim));
    painter.line_segment(
        [Pos2::new(center.x - radius, center.y), Pos2::new(center.x + radius, center.y)],
        Stroke::new(1.0, graticule_dim),
    );
    painter.line_segment(
        [Pos2::new(center.x, center.y - radius), Pos2::new(center.x, center.y + radius)],
        Stroke::new(1.0, graticule_dim),
    );

    // Skin Tone Indicator Line (BT.709 / NTSC I-line at ~123 deg in Cb/Cr space)
    let skin_angle = 123.0_f32.to_radians();
    let skin_end = Pos2::new(
        center.x + radius * skin_angle.cos(),
        center.y - radius * skin_angle.sin(),
    );
    painter.line_segment(
        [center, skin_end],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(232, 150, 58, 95)),
    );

    // 6 calibrated SMPTE 75% color target boxes (exact BT.709 Cb/Cr vectors)
    let targets: [(&str, [f32; 3], Color32); 6] = [
        ("R", [1.0, 0.0, 0.0], Color32::from_rgb(228, 86, 82)),
        ("Mg", [1.0, 0.0, 1.0], Color32::from_rgb(214, 98, 214)),
        ("B", [0.0, 0.0, 1.0], Color32::from_rgb(86, 146, 236)),
        ("Cy", [0.0, 1.0, 1.0], Color32::from_rgb(82, 206, 218)),
        ("G", [0.0, 1.0, 0.0], Color32::from_rgb(86, 204, 126)),
        ("Yl", [1.0, 1.0, 0.0], Color32::from_rgb(228, 204, 82)),
    ];
    for (tag, rgb, col) in targets {
        let uv = srgb_to_bt709_uv(rgb);
        let tp = Pos2::new(
            center.x + uv[0] * 0.75 * radius,
            center.y - uv[1] * 0.75 * radius,
        );
        let box_rect = Rect::from_center_size(tp, Vec2::splat(7.0));
        let box_col = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 150);
        painter.rect_stroke(box_rect, CornerRadius::same(1), Stroke::new(1.0, box_col), StrokeKind::Inside);
        let lbl_pos = Pos2::new(
            center.x + uv[0] * 0.91 * radius,
            center.y - uv[1] * 0.91 * radius,
        );
        painter.text(
            lbl_pos,
            egui::Align2::CENTER_CENTER,
            tag,
            FontId::monospace(8.5),
            Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 185),
        );
    }

    // Colorized phosphor scatter trace
    let size = vs.size.max(1);
    let max_d = vs.max_density.max(1) as f32;
    let dot_r = (radius * 2.0 / size as f32).clamp(1.2, 2.6) * 0.65;
    for vy in 0..size {
        let v = 1.0 - (vy as f32 / (size - 1) as f32) * 2.0;
        let row = vy * size;
        for vx in 0..size {
            let count = vs.bins[row + vx];
            if count == 0 {
                continue;
            }
            let u = (vx as f32 / (size - 1) as f32) * 2.0 - 1.0;
            if u * u + v * v > 1.02 {
                continue;
            }
            let norm = (count as f32 / max_d).clamp(0.0, 1.0).powf(0.45);
            let alpha = (36.0 + norm * 214.0).clamp(28.0, 250.0) as u8;

            // BT.709 YCbCr -> subtle phosphor RGB tint at mid luminance
            let cb = u * 0.5;
            let cr = v * 0.5;
            let y_mid = 0.68;
            let r = ((y_mid + 1.5748 * cr).clamp(0.15, 1.0) * 255.0) as u8;
            let g = ((y_mid - 0.1873 * cb - 0.4681 * cr).clamp(0.15, 1.0) * 255.0) as u8;
            let b = ((y_mid + 1.8556 * cb).clamp(0.15, 1.0) * 255.0) as u8;

            let sp = Pos2::new(center.x + u * radius, center.y - v * radius);
            painter.circle_filled(sp, dot_r, Color32::from_rgba_unmultiplied(r, g, b, alpha));
        }
    }
}

/// Live DaVinci Resolve **RGB Parade** waveform scope (10-bit 0..1023 calibrated graticule).
pub fn draw_dr_parade(ui: &mut Ui, parade: &ParadeData) {
    let avail = ui.available_size();
    let w = avail.x.max(192.0);
    let h = avail.y.clamp(120.0, 184.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, CornerRadius::same(6), DR_BG_VIEWER);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, DR_BORDER_SUBTLE),
        StrokeKind::Inside,
    );

    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + 32.0, rect.top() + 8.0),
        Pos2::new(rect.right() - 8.0, rect.bottom() - 8.0),
    );
    if !plot.is_positive() {
        return;
    }

    for (frac, lbl) in [
        (0.0_f32, "1023"),
        (0.25, "768"),
        (0.50, "512"),
        (0.75, "256"),
        (1.0, "0"),
    ] {
        let y = plot.top() + plot.height() * frac;
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(237, 237, 237, 18)),
        );
        painter.text(
            Pos2::new(plot.left() - 4.0, y),
            egui::Align2::RIGHT_CENTER,
            lbl,
            FontId::monospace(8.5),
            DR_TEXT_MUTED,
        );
    }

    let gap = 4.0;
    let ch_w = ((plot.width() - gap * 2.0) / 3.0).max(12.0);
    let channels: [(&[u16], (u8, u8, u8), usize); 3] = [
        (&parade.r, (245, 76, 72), 0),
        (&parade.g, (72, 224, 118), 1),
        (&parade.b, (74, 152, 255), 2),
    ];

    let max_log = ((parade.max_density as f32) + 1.0).ln().max(0.5);
    let cols = parade.width.max(1);
    let bins = parade.bins.max(1);
    let cell_w = (ch_w / cols as f32).max(1.0);
    let cell_h = (plot.height() / bins as f32).max(1.2);

    for (grid, (cr, cg, cb), ch_idx) in channels {
        let base_x = plot.left() + ch_idx as f32 * (ch_w + gap);

        if ch_idx > 0 {
            let sx = base_x - gap * 0.5;
            painter.line_segment(
                [Pos2::new(sx, plot.top()), Pos2::new(sx, plot.bottom())],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(237, 237, 237, 20)),
            );
        }

        for b in 0..bins {
            let y_top = plot.bottom() - (b + 1) as f32 * (plot.height() / bins as f32);
            let row_offset = b * cols;
            for x in 0..cols {
                let count = grid[row_offset + x];
                if count == 0 {
                    continue;
                }
                let intensity = (((count as f32) + 1.0).ln() / max_log).clamp(0.18, 1.0);
                let alpha = (intensity * 235.0) as u8;
                let col = Color32::from_rgba_unmultiplied(cr, cg, cb, alpha);
                let px = base_x + x as f32 * (ch_w / cols as f32);
                let cell = Rect::from_min_size(Pos2::new(px, y_top), Vec2::new(cell_w, cell_h));
                painter.rect_filled(cell, CornerRadius::ZERO, col);
            }
        }
    }
}

/// Live RGB + Luminance Histogram scope.
pub fn draw_dr_histogram(ui: &mut Ui, hist: &HistogramData) {
    let avail = ui.available_size();
    let w = avail.x.max(192.0);
    let h = avail.y.clamp(120.0, 184.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, CornerRadius::same(6), DR_BG_VIEWER);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, DR_BORDER_SUBTLE),
        StrokeKind::Inside,
    );

    let inner = rect.shrink(8.0);
    for frac in [0.25_f32, 0.50, 0.75] {
        let x = inner.left() + inner.width() * frac;
        painter.line_segment(
            [Pos2::new(x, inner.top()), Pos2::new(x, inner.bottom())],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(237, 237, 237, 18)),
        );
    }

    let max_c = hist.max_count.max(1) as f32;
    let bin_w = inner.width() / 256.0;

    let draw_ch = |bins: &[u32; 256], col: Color32| {
        for (i, &count) in bins.iter().enumerate() {
            if count == 0 {
                continue;
            }
            let bh = (count as f32 / max_c).min(1.0) * inner.height();
            let x0 = inner.left() + i as f32 * bin_w;
            let x1 = (x0 + bin_w.max(1.0)).min(inner.right());
            let bar = Rect::from_min_max(
                Pos2::new(x0, inner.bottom() - bh),
                Pos2::new(x1, inner.bottom()),
            );
            painter.rect_filled(bar, CornerRadius::ZERO, col);
        }
    };

    draw_ch(&hist.r, Color32::from_rgba_unmultiplied(238, 72, 72, 120));
    draw_ch(&hist.g, Color32::from_rgba_unmultiplied(72, 214, 112, 120));
    draw_ch(&hist.b, Color32::from_rgba_unmultiplied(74, 152, 255, 125));
    draw_ch(&hist.luma, Color32::from_rgba_unmultiplied(237, 237, 237, 85));
}

/// Gallery Still card showing a live 5-swatch color look preview on the 4px grid.
pub fn draw_still_card(ui: &mut Ui, name: &str, params: &GradeParams, is_active: bool) -> Response {
    let w = ui.available_width().max(128.0);
    let h = 48.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let painter = ui.painter();

    let bg = if is_active {
        DR_BG_CARD
    } else if resp.hovered() {
        DR_BG_HOVER
    } else {
        DR_BG_WELL
    };
    let border = if is_active {
        DR_AMBER
    } else if resp.hovered() {
        Color32::from_rgba_unmultiplied(237, 237, 237, 44)
    } else {
        DR_BORDER_SUBTLE
    };

    painter.rect_filled(rect, CornerRadius::same(6), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(if is_active { 1.5 } else { 1.0 }, border),
        StrokeKind::Inside,
    );
    if is_active {
        paint_top_highlight(painter, rect);
    }

    let ref_lin: [[f32; 3]; 5] = [
        [0.02, 0.025, 0.04],
        [0.14, 0.22, 0.36],
        [0.34, 0.22, 0.16],
        [0.24, 0.34, 0.14],
        [0.82, 0.74, 0.62],
    ];
    let strip = Rect::from_min_max(
        Pos2::new(rect.left() + 6.0, rect.top() + 6.0),
        Pos2::new(rect.right() - 6.0, rect.top() + 22.0),
    );
    let sw_w = strip.width() / 5.0;
    for (i, &lin) in ref_lin.iter().enumerate() {
        let g = apply_grade_cpu(lin, params);
        let col = Color32::from_rgb(
            (g[0] * 255.0).round() as u8,
            (g[1] * 255.0).round() as u8,
            (g[2] * 255.0).round() as u8,
        );
        let r = Rect::from_min_max(
            Pos2::new(strip.left() + i as f32 * sw_w, strip.top()),
            Pos2::new(strip.left() + (i + 1) as f32 * sw_w, strip.bottom()),
        );
        painter.rect_filled(r, CornerRadius::ZERO, col);
    }
    painter.rect_stroke(
        strip,
        CornerRadius::ZERO,
        Stroke::new(1.0, DR_BORDER_DARK),
        StrokeKind::Outside,
    );

    painter.text(
        Pos2::new(rect.left() + 8.0, rect.bottom() - 12.0),
        egui::Align2::LEFT_CENTER,
        name,
        FontId::proportional(11.5),
        if is_active { DR_AMBER } else { DR_TEXT },
    );

    resp
}

/// Subtle hairline border around the graded image inside the Color Viewer.
pub fn draw_viewer_frame(ui: &Ui, image_rect: Rect, canvas_rect: Rect) {
    let clipped = image_rect.intersect(canvas_rect);
    if !clipped.is_positive() {
        return;
    }
    ui.painter_at(canvas_rect).rect_stroke(
        image_rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(237, 237, 237, 22)),
        StrokeKind::Outside,
    );
}

/// Interactive Image Wipe (Before/After split line) over the Viewer.
pub fn draw_split_overlay(
    ui: &mut Ui,
    canvas_rect: Rect,
    image_rect: Rect,
    split_x: &mut f32,
) -> bool {
    let line_x = egui::lerp(image_rect.left()..=image_rect.right(), *split_x);
    let clamped_x = line_x.clamp(canvas_rect.left(), canvas_rect.right());
    let top_y = image_rect.top().max(canvas_rect.top());
    let bot_y = image_rect.bottom().min(canvas_rect.bottom());

    if bot_y <= top_y {
        return false;
    }

    let handle_rect = Rect::from_min_max(
        egui::pos2(clamped_x - 12.0, top_y),
        egui::pos2(clamped_x + 12.0, bot_y),
    );
    let resp = ui.interact(
        handle_rect,
        ui.scope_id().with("split_wipe_handle"),
        Sense::drag(),
    );
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    if resp.dragged()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let w = image_rect.width().max(1.0);
        *split_x = ((pos.x - image_rect.left()) / w).clamp(0.0, 1.0);
    }

    let painter = ui.painter_at(canvas_rect);
    painter.line_segment(
        [egui::pos2(clamped_x, top_y), egui::pos2(clamped_x, bot_y)],
        Stroke::new(3.0, Color32::from_rgba_unmultiplied(0, 0, 0, 140)),
    );
    painter.line_segment(
        [egui::pos2(clamped_x, top_y), egui::pos2(clamped_x, bot_y)],
        Stroke::new(1.5, DR_AMBER),
    );

    let mid_y = 0.5 * (top_y + bot_y);
    let handle_center = egui::pos2(clamped_x, mid_y);
    painter.circle(
        handle_center,
        12.0,
        Color32::from_rgba_unmultiplied(20, 20, 21, 235),
        Stroke::new(1.5, DR_AMBER),
    );
    paint_icon(
        &painter,
        Rect::from_center_size(handle_center, Vec2::splat(13.0)),
        UiIcon::SplitArrows,
        DR_TEXT,
    );

    let badge_y = top_y + 16.0;
    if clamped_x - image_rect.left().max(canvas_rect.left()) > 76.0 {
        let p = egui::pos2(clamped_x - 44.0, badge_y);
        let r = Rect::from_center_size(p, Vec2::new(64.0, 20.0));
        painter.rect_filled(
            r,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(20, 20, 21, 220),
        );
        painter.rect_stroke(
            r,
            CornerRadius::same(4),
            Stroke::new(1.0, DR_BORDER_SUBTLE),
            StrokeKind::Inside,
        );
        painter.text(
            p,
            egui::Align2::CENTER_CENTER,
            "Original",
            FontId::proportional(10.5),
            DR_TEXT,
        );
    }
    if image_rect.right().min(canvas_rect.right()) - clamped_x > 76.0 {
        let p = egui::pos2(clamped_x + 42.0, badge_y);
        let r = Rect::from_center_size(p, Vec2::new(60.0, 20.0));
        painter.rect_filled(
            r,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(232, 150, 58, 232),
        );
        painter.text(
            p,
            egui::Align2::CENTER_CENTER,
            "Graded",
            FontId::proportional(10.5),
            DR_ON_AMBER,
        );
    }

    resp.dragged()
}
