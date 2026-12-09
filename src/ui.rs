use eframe::egui::{
    self, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, Stroke, StrokeKind, Vec2,
};

pub const BG: Color32 = Color32::from_rgb(23, 25, 29);
pub const BAR: Color32 = Color32::from_rgb(27, 29, 33);
pub const CARD: Color32 = Color32::from_rgb(32, 35, 39);
pub const BORDER: Color32 = Color32::from_rgb(55, 58, 64);
pub const MUTED: Color32 = Color32::from_rgb(170, 174, 182);
pub const BLUE: Color32 = Color32::from_rgb(48, 126, 225);
pub const ACTIVE: Color32 = Color32::from_rgb(35, 50, 69);

pub fn panel(fill: Color32, x: i8, y: i8) -> Frame {
    Frame::new()
        .fill(fill)
        .inner_margin(Margin::symmetric(x, y))
}

pub fn card(selected: bool, padding: i8) -> Frame {
    Frame::new()
        .fill(if selected {
            Color32::from_rgb(28, 45, 62)
        } else {
            CARD
        })
        .stroke(Stroke::new(1.0_f32, if selected { BLUE } else { BORDER }))
        .corner_radius(7)
        .inner_margin(padding)
}

pub fn style() -> egui::Style {
    use egui::{TextStyle, Visuals};
    let mut style = egui::Style {
        visuals: Visuals::dark(),
        ..Default::default()
    };
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.interact_size.y = 25.0;
    style.spacing.slider_rail_height = 6.0;
    style.visuals.panel_fill = BG;
    style.visuals.slider_trailing_fill = true;
    style.visuals.widgets.noninteractive.fg_stroke =
        Stroke::new(1.0_f32, Color32::from_rgb(240, 244, 249));
    style.visuals.window_fill = BAR;
    style.visuals.extreme_bg_color = Color32::from_rgb(20, 22, 25);
    style.visuals.selection.bg_fill = BLUE;
    style.visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    for widget in [
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.hovered,
        &mut style.visuals.widgets.active,
    ] {
        widget.corner_radius = CornerRadius::same(5);
        widget.bg_stroke = Stroke::new(1.0_f32, BORDER);
        widget.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(235, 239, 245));
    }
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(42, 45, 50);
    style.visuals.widgets.inactive.weak_bg_fill = style.visuals.widgets.inactive.bg_fill;
    style.visuals.widgets.hovered.weak_bg_fill = ACTIVE;
    style.visuals.widgets.active.weak_bg_fill = BLUE;
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::proportional(20.0));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(14.0));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(14.0));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(12.5));
    style
}

pub fn icon(ui: &mut egui::Ui, kind: usize) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
    let p = ui.painter();
    let c = r.center();
    let pen = Stroke::new(1.35_f32, Color32::from_rgb(209, 214, 222));
    let point = |x, y| Pos2::new(c.x + x, c.y + y);
    match kind {
        1 => {
            for (x, h) in [
                (-9.0, 3.0),
                (-5.0, 7.0),
                (0.0, 10.0),
                (5.0, 6.0),
                (9.0, 3.0),
            ] {
                p.line_segment([point(x, -h), point(x, h)], pen);
            }
        }
        2 => {
            for (x, y) in [(-6.0, 7.0), (6.0, 4.0)] {
                p.circle_filled(point(x, y), 3.2, pen.color);
                p.line_segment([point(x + 2.4, y), point(x + 2.4, y - 14.0)], pen);
            }
            p.line_segment([point(-3.6, -7.0), point(8.4, -10.0)], pen);
        }
        3 => {
            p.rect_stroke(
                Rect::from_center_size(c, egui::vec2(16.0, 22.0)),
                2,
                pen,
                StrokeKind::Inside,
            );
            for y in [-4.0, 0.0, 4.0] {
                p.line_segment([point(-4.0, y), point(4.0, y)], pen);
            }
        }
        _ => {
            p.rect_stroke(
                Rect::from_center_size(c, egui::vec2(20.0, 16.0)),
                2,
                pen,
                StrokeKind::Inside,
            );
            for x in [-6.0, 6.0] {
                p.line_segment([point(x, -7.0), point(x, 7.0)], pen);
            }
            for y in [-3.0, 2.0] {
                for x in [-9.0, 6.0] {
                    p.line_segment([point(x, y), point(x + 3.0, y)], pen);
                }
            }
        }
    }
}

fn paint_checkmark(ui: &egui::Ui, rect: Rect, selected: bool) {
    let rect = Rect::from_center_size(rect.center(), Vec2::splat(19.0));
    ui.painter()
        .rect_filled(rect, 5, if selected { BLUE } else { BG });
    if selected {
        let path = vec![
            rect.center() + egui::vec2(-4.3, 0.0),
            rect.center() + egui::vec2(-1.2, 3.2),
            rect.center() + egui::vec2(5.1, -3.6),
        ];
        ui.painter().add(egui::Shape::line(
            path,
            Stroke::new(1.8_f32, Color32::WHITE),
        ));
    } else {
        ui.painter()
            .rect_stroke(rect, 5, Stroke::new(1.0_f32, BORDER), StrokeKind::Inside);
    }
}

pub fn checkbox(ui: &mut egui::Ui, selected: &mut bool, label: &str) {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(25.0), egui::Sense::click());
    if response.clicked() {
        *selected = !*selected;
    }
    if response.has_focus() {
        ui.painter()
            .rect_stroke(rect, 5, Stroke::new(1.0_f32, BLUE), StrokeKind::Inside);
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::Checkbox,
            ui.is_enabled(),
            *selected,
            label,
        )
    });
    paint_checkmark(ui, rect, *selected);
}

pub fn checkmark(ui: &mut egui::Ui, selected: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(19.0), egui::Sense::hover());
    paint_checkmark(ui, rect, selected);
}

pub enum TransportIcon {
    Play,
    Pause,
    Back,
    Forward,
    Volume,
    PictureInPicture,
    Fullscreen,
}

pub fn transport_button(ui: &mut egui::Ui, icon: TransportIcon, label: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::click());
    let p = ui.painter();
    if response.hovered() || response.has_focus() {
        p.rect_filled(rect, 6, ACTIVE);
    }
    let center = rect.center();
    let point = |x, y| center + egui::vec2(x, y);
    let line = Stroke::new(1.3_f32, Color32::WHITE);
    match icon {
        TransportIcon::Play => {
            p.add(egui::Shape::convex_polygon(
                vec![point(-5.0, -8.0), point(8.0, 0.0), point(-5.0, 8.0)],
                Color32::WHITE,
                Stroke::NONE,
            ));
        }
        TransportIcon::Pause => {
            for x in [-4.0, 4.0] {
                p.line_segment(
                    [point(x, -7.0), point(x, 7.0)],
                    Stroke::new(3.0_f32, Color32::WHITE),
                );
            }
        }
        TransportIcon::Back | TransportIcon::Forward => {
            let direction = if matches!(icon, TransportIcon::Back) {
                1.0
            } else {
                -1.0
            };
            let arc = (0..=17)
                .map(|i| {
                    let angle = i as f32 * 0.30;
                    point(-direction * 8.0 * angle.sin(), -8.0 * angle.cos())
                })
                .collect();
            p.add(egui::Shape::line(arc, line));
            p.add(egui::Shape::line(
                vec![
                    point(-1.0 * direction, -11.0),
                    point(2.0 * direction, -8.0),
                    point(-1.0 * direction, -5.0),
                ],
                line,
            ));
            p.text(
                center + egui::vec2(0.0, 2.0),
                egui::Align2::CENTER_CENTER,
                "10",
                FontId::proportional(9.0),
                Color32::WHITE,
            );
        }
        TransportIcon::Volume => {
            p.add(egui::Shape::closed_line(
                vec![
                    point(-8.0, -2.0),
                    point(-4.0, -2.0),
                    point(0.0, -6.0),
                    point(0.0, 6.0),
                    point(-4.0, 2.0),
                    point(-8.0, 2.0),
                ],
                line,
            ));
            p.add(egui::Shape::line(
                vec![point(4.0, -4.0), point(6.0, 0.0), point(4.0, 4.0)],
                line,
            ));
            p.add(egui::Shape::line(
                vec![point(7.0, -6.0), point(10.0, 0.0), point(7.0, 6.0)],
                line,
            ));
        }
        TransportIcon::PictureInPicture => {
            p.rect_stroke(
                Rect::from_center_size(center, Vec2::new(18.0, 13.0)),
                2,
                line,
                StrokeKind::Inside,
            );
            p.rect_filled(
                Rect::from_min_size(point(1.0, 0.5), Vec2::new(6.0, 4.0)),
                1,
                Color32::WHITE,
            );
        }
        TransportIcon::Fullscreen => {
            for (x, y) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
                p.add(egui::Shape::line(
                    vec![
                        point(x * 8.0, y * 3.0),
                        point(x * 8.0, y * 8.0),
                        point(x * 3.0, y * 8.0),
                    ],
                    line,
                ));
            }
        }
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    response.on_hover_text(label)
}

pub enum Symbol {
    Film,
    Home,
    Queue,
    Clock,
    ChevronDown,
    Folder,
    Export,
}

pub fn outline_symbol(ui: &egui::Ui, center: Pos2, symbol: Symbol) {
    paint_symbol(ui.painter(), center, symbol);
}

pub fn paint_symbol(painter: &egui::Painter, center: Pos2, symbol: Symbol) {
    let point = |x, y| center + Vec2::new(x, y);
    let outline = Stroke::new(1.3_f32, Color32::WHITE);
    match symbol {
        Symbol::Film => {
            let frame = Rect::from_center_size(center, Vec2::new(19.0, 14.0));
            painter.rect_stroke(frame, 2, outline, StrokeKind::Inside);
            for x in [-5.0, 5.0] {
                painter.line_segment([point(x, -6.0), point(x, 6.0)], outline);
            }
            for y in [-3.0, 1.0, 4.0] {
                painter.line_segment([point(-9.0, y), point(-5.0, y)], outline);
                painter.line_segment([point(5.0, y), point(9.0, y)], outline);
            }
        }
        Symbol::Home => {
            painter.add(egui::Shape::line(
                vec![point(-8.0, -1.0), point(0.0, -8.0), point(8.0, -1.0)],
                outline,
            ));
            painter.add(egui::Shape::line(
                vec![
                    point(-6.0, -2.0),
                    point(-6.0, 7.0),
                    point(-2.0, 7.0),
                    point(-2.0, 2.0),
                    point(2.0, 2.0),
                    point(2.0, 7.0),
                    point(6.0, 7.0),
                    point(6.0, -2.0),
                ],
                outline,
            ));
        }
        Symbol::Queue => {
            for y in [-5.0, 0.0, 5.0] {
                painter.circle_filled(point(-7.0, y), 1.1, Color32::WHITE);
                painter.line_segment([point(-3.0, y), point(8.0, y)], outline);
            }
        }
        Symbol::Clock => {
            painter.circle_stroke(center, 6.5, outline);
            painter.add(egui::Shape::line(
                vec![point(0.0, -3.5), center, point(3.0, 1.0)],
                outline,
            ));
        }
        Symbol::ChevronDown => {
            painter.add(egui::Shape::line(
                vec![point(-4.5, -2.0), point(0.0, 2.0), point(4.5, -2.0)],
                outline,
            ));
        }
        Symbol::Folder => {
            let points = vec![
                point(-9.0, 6.0),
                point(-9.0, -7.0),
                point(-2.0, -7.0),
                point(1.0, -4.0),
                point(9.0, -4.0),
                point(9.0, 6.0),
            ];
            painter.add(egui::Shape::convex_polygon(
                points,
                ACTIVE,
                Stroke::new(1.3_f32, Color32::from_rgb(139, 188, 255)),
            ));
        }
        Symbol::Export => {
            painter.add(egui::Shape::line(
                vec![
                    point(-8.0, 0.0),
                    point(-8.0, 8.0),
                    point(8.0, 8.0),
                    point(8.0, 0.0),
                ],
                outline,
            ));
            painter.line_segment([point(0.0, 4.0), point(0.0, -8.0)], outline);
            painter.add(egui::Shape::line(
                vec![point(-4.0, -4.0), point(0.0, -8.0), point(4.0, -4.0)],
                outline,
            ));
        }
    }
}

pub fn chevron_button(ui: &mut egui::Ui, up: bool, enabled: bool, label: &str) -> egui::Response {
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(19.0, 14.0), sense);
    if enabled && (response.hovered() || response.has_focus()) {
        ui.painter().rect_filled(rect, 4, ACTIVE);
    }
    let center = rect.center();
    let direction = if up { -1.0 } else { 1.0 };
    let color = if enabled { Color32::WHITE } else { MUTED };
    ui.painter().add(egui::Shape::line(
        vec![
            center + Vec2::new(-3.5, -direction * 2.0),
            center + Vec2::new(0.0, direction * 2.0),
            center + Vec2::new(3.5, -direction * 2.0),
        ],
        Stroke::new(1.2_f32, color),
    ));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    response.on_hover_text(label)
}

pub fn spinner(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
    let rotation = ui.input(|input| input.time as f32 * 6.0);
    let arc = (0..=20)
        .map(|index| {
            let angle = rotation + index as f32 * 0.22;
            rect.center() + 6.0 * Vec2::angled(angle)
        })
        .collect();
    ui.painter()
        .add(egui::Shape::line(arc, Stroke::new(2.0_f32, BLUE)));
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(16));
}

pub fn media_slider(
    ui: &mut egui::Ui,
    value: &mut f64,
    maximum: f64,
    width: f32,
) -> egui::Response {
    ui.scope(|ui| {
        let spacing = ui.spacing_mut();
        spacing.slider_width = width;
        spacing.interact_size.y = 15.0;
        let widgets = &mut ui.visuals_mut().widgets;
        for widget in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            widget.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
            widget.bg_stroke = Stroke::NONE;
            widget.bg_fill = Color32::from_rgb(65, 72, 83);
            widget.weak_bg_fill = Color32::WHITE;
        }
        ui.add(egui::Slider::new(value, 0.0..=maximum.max(0.01)).show_value(false))
    })
    .inner
}

pub fn choice<T: Copy + PartialEq, S: AsRef<str>, const N: usize>(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    value: &mut T,
    options: [(T, S); N],
    width: f32,
) {
    if let Some((_, label)) = options.iter().find(|(option, _)| option == value) {
        egui::ComboBox::from_id_salt(id)
            .selected_text(label.as_ref())
            .width(width)
            .show_ui(ui, |ui| {
                for (option, name) in &options {
                    ui.selectable_value(value, *option, name.as_ref());
                }
            });
    }
}

pub fn single_line(
    painter: &egui::Painter,
    text: &str,
    size: f32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(
        text.to_owned(),
        FontId::proportional(size),
        Color32::WHITE,
    );
    job.wrap.max_width = width.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    painter.layout_job(job)
}
