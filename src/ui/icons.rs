use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};

pub fn draw_status_dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

pub fn draw_server_icon(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
    let p = ui.painter();
    let r1 = Rect::from_min_max(
        Pos2::new(rect.left() + 2.0, rect.top() + 2.0),
        Pos2::new(rect.right() - 2.0, rect.top() + 6.5),
    );
    let r2 = Rect::from_min_max(
        Pos2::new(rect.left() + 2.0, rect.top() + 8.0),
        Pos2::new(rect.right() - 2.0, rect.top() + 12.5),
    );
    p.rect_stroke(r1, 1.5, Stroke::new(1.2_f32, color), egui::StrokeKind::Inside);
    p.rect_stroke(r2, 1.5, Stroke::new(1.2_f32, color), egui::StrokeKind::Inside);
    p.circle_filled(Pos2::new(r1.right() - 3.0, r1.center().y), 1.0, color);
    p.circle_filled(Pos2::new(r2.right() - 3.0, r2.center().y), 1.0, color);
}

pub fn draw_database_icon(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let w = 9.0;
    let left = c.x - w / 2.0;
    let right = c.x + w / 2.0;
    let top = rect.top() + 2.5;
    let bot = rect.bottom() - 2.5;
    p.line_segment(
        [Pos2::new(left, top + 2.0), Pos2::new(left, bot - 1.5)],
        Stroke::new(1.2_f32, color),
    );
    p.line_segment(
        [Pos2::new(right, top + 2.0), Pos2::new(right, bot - 1.5)],
        Stroke::new(1.2_f32, color),
    );
    p.rect_stroke(
        Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, top + 3.5)),
        2.0,
        Stroke::new(1.2_f32, color),
        egui::StrokeKind::Inside,
    );
    p.line_segment(
        [Pos2::new(left, bot - 1.5), Pos2::new(right, bot - 1.5)],
        Stroke::new(1.2_f32, color),
    );
}

pub fn draw_table_icon(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
    let p = ui.painter();
    let r = rect.shrink(2.0);
    p.rect_stroke(r, 1.5, Stroke::new(1.2_f32, color), egui::StrokeKind::Inside);
    p.line_segment(
        [Pos2::new(r.left(), r.top() + 3.5), Pos2::new(r.right(), r.top() + 3.5)],
        Stroke::new(1.2_f32, color),
    );
    p.line_segment(
        [Pos2::new(r.center().x, r.top() + 3.5), Pos2::new(r.center().x, r.bottom())],
        Stroke::new(1.0_f32, color),
    );
}

pub fn draw_schema_icon(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
    let c = rect.center();
    let r = 4.5;
    let pts = vec![
        Pos2::new(c.x, c.y - r),
        Pos2::new(c.x + r, c.y),
        Pos2::new(c.x, c.y + r),
        Pos2::new(c.x - r, c.y),
    ];
    ui.painter()
        .add(egui::Shape::closed_line(pts, Stroke::new(1.2_f32, color)));
}

#[derive(Clone, Copy)]
pub enum ToolbarIcon {
    Play,
    Stop,
    Open,
    Save,
    Clear,
    Plus,
    Trash,
    Copy,
    Download,
    Explorer,
    QuerySql,
    Settings,
    Search,
}

pub fn icon_button(
    ui: &mut egui::Ui,
    icon: ToolbarIcon,
    enabled: bool,
    tint: Color32,
    fill_bg: Option<Color32>,
    tooltip: &str,
) -> egui::Response {
    let size = Vec2::new(28.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(
        size,
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );

    let bg = if !enabled {
        Color32::TRANSPARENT
    } else if let Some(f) = fill_bg {
        if resp.hovered() {
            f.linear_multiply(0.9)
        } else {
            f
        }
    } else if resp.is_pointer_button_down_on() {
        Color32::from_rgb(219, 234, 254)
    } else if resp.hovered() {
        Color32::from_rgb(235, 240, 247)
    } else {
        Color32::TRANSPARENT
    };

    let stroke = if enabled && (resp.hovered() || fill_bg.is_some()) {
        Stroke::new(1.0_f32, Color32::from_rgb(203, 213, 225))
    } else {
        Stroke::NONE
    };

    let p = ui.painter();
    p.rect(rect, 4.0, bg, stroke, egui::StrokeKind::Inside);

    let fg = if enabled {
        tint
    } else {
        Color32::from_rgb(180, 188, 198)
    };
    let c = rect.center();

    match icon {
        ToolbarIcon::Play => {
            let pts = vec![
                Pos2::new(c.x - 4.0, c.y - 5.5),
                Pos2::new(c.x + 5.5, c.y),
                Pos2::new(c.x - 4.0, c.y + 5.5),
            ];
            p.add(egui::Shape::convex_polygon(pts, fg, Stroke::NONE));
        }
        ToolbarIcon::Stop => {
            let r = Rect::from_center_size(c, Vec2::splat(9.5));
            p.rect_filled(r, 1.5, fg);
        }
        ToolbarIcon::Open => {
            let r = Rect::from_center_size(c + Vec2::new(0.0, 1.0), Vec2::new(12.0, 8.5));
            p.rect_stroke(r, 1.5, Stroke::new(1.4_f32, fg), egui::StrokeKind::Inside);
            p.line_segment(
                [
                    Pos2::new(r.left(), r.top()),
                    Pos2::new(r.left() + 4.5, r.top() - 2.5),
                ],
                Stroke::new(1.4_f32, fg),
            );
            p.line_segment(
                [
                    Pos2::new(r.left() + 4.5, r.top() - 2.5),
                    Pos2::new(r.left() + 7.5, r.top()),
                ],
                Stroke::new(1.4_f32, fg),
            );
        }
        ToolbarIcon::Save => {
            let r = Rect::from_center_size(c, Vec2::splat(11.5));
            p.rect_stroke(r, 1.5, Stroke::new(1.4_f32, fg), egui::StrokeKind::Inside);
            let top = Rect::from_min_max(
                Pos2::new(r.left() + 2.5, r.top()),
                Pos2::new(r.right() - 2.5, r.top() + 4.5),
            );
            p.rect_stroke(top, 0.5, Stroke::new(1.1_f32, fg), egui::StrokeKind::Inside);
            let bot = Rect::from_min_max(
                Pos2::new(r.left() + 2.5, r.bottom() - 4.5),
                Pos2::new(r.right() - 2.5, r.bottom()),
            );
            p.rect_stroke(bot, 0.5, Stroke::new(1.1_f32, fg), egui::StrokeKind::Inside);
        }
        ToolbarIcon::Clear => {
            p.line_segment(
                [Pos2::new(c.x - 4.5, c.y - 4.5), Pos2::new(c.x + 4.5, c.y + 4.5)],
                Stroke::new(1.6_f32, fg),
            );
            p.line_segment(
                [Pos2::new(c.x + 4.5, c.y - 4.5), Pos2::new(c.x - 4.5, c.y + 4.5)],
                Stroke::new(1.6_f32, fg),
            );
        }
        ToolbarIcon::Plus => {
            p.line_segment(
                [Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 5.0, c.y)],
                Stroke::new(1.7_f32, fg),
            );
            p.line_segment(
                [Pos2::new(c.x, c.y - 5.0), Pos2::new(c.x, c.y + 5.0)],
                Stroke::new(1.7_f32, fg),
            );
        }
        ToolbarIcon::Trash => {
            let body = Rect::from_min_max(
                Pos2::new(c.x - 4.5, c.y - 2.5),
                Pos2::new(c.x + 4.5, c.y + 5.5),
            );
            p.rect_stroke(body, 1.0, Stroke::new(1.3_f32, fg), egui::StrokeKind::Inside);
            p.line_segment(
                [Pos2::new(c.x - 5.5, c.y - 3.0), Pos2::new(c.x + 5.5, c.y - 3.0)],
                Stroke::new(1.4_f32, fg),
            );
            p.line_segment(
                [Pos2::new(c.x - 2.0, c.y - 5.0), Pos2::new(c.x + 2.0, c.y - 5.0)],
                Stroke::new(1.4_f32, fg),
            );
        }
        ToolbarIcon::Copy => {
            let r1 = Rect::from_min_max(
                Pos2::new(c.x - 4.5, c.y - 4.5),
                Pos2::new(c.x + 2.0, c.y + 2.5),
            );
            let r2 = Rect::from_min_max(
                Pos2::new(c.x - 1.5, c.y - 1.5),
                Pos2::new(c.x + 5.0, c.y + 5.5),
            );
            p.rect_stroke(r1, 1.0, Stroke::new(1.2_f32, fg), egui::StrokeKind::Inside);
            p.rect_stroke(r2, 1.0, Stroke::new(1.2_f32, fg), egui::StrokeKind::Inside);
        }
        ToolbarIcon::Download => {
            p.line_segment(
                [Pos2::new(c.x, c.y - 5.5), Pos2::new(c.x, c.y + 2.0)],
                Stroke::new(1.5_f32, fg),
            );
            p.line_segment(
                [Pos2::new(c.x - 3.5, c.y - 1.0), Pos2::new(c.x, c.y + 2.5)],
                Stroke::new(1.5_f32, fg),
            );
            p.line_segment(
                [Pos2::new(c.x + 3.5, c.y - 1.0), Pos2::new(c.x, c.y + 2.5)],
                Stroke::new(1.5_f32, fg),
            );
            p.line_segment(
                [Pos2::new(c.x - 5.0, c.y + 5.0), Pos2::new(c.x + 5.0, c.y + 5.0)],
                Stroke::new(1.5_f32, fg),
            );
        }
        ToolbarIcon::Explorer => {
            // Tree hierarchy icon
            p.rect_stroke(
                Rect::from_min_max(Pos2::new(c.x - 5.5, c.y - 5.5), Pos2::new(c.x - 0.5, c.y - 1.5)),
                1.0,
                Stroke::new(1.3_f32, fg),
                egui::StrokeKind::Inside,
            );
            p.rect_stroke(
                Rect::from_min_max(Pos2::new(c.x + 0.5, c.y + 1.5), Pos2::new(c.x + 5.5, c.y + 5.5)),
                1.0,
                Stroke::new(1.3_f32, fg),
                egui::StrokeKind::Inside,
            );
            p.line_segment(
                [Pos2::new(c.x - 3.0, c.y - 1.5), Pos2::new(c.x - 3.0, c.y + 3.5)],
                Stroke::new(1.3_f32, fg),
            );
            p.line_segment(
                [Pos2::new(c.x - 3.0, c.y + 3.5), Pos2::new(c.x + 0.5, c.y + 3.5)],
                Stroke::new(1.3_f32, fg),
            );
        }
        ToolbarIcon::QuerySql => {
            // Terminal / Query window icon
            let r = Rect::from_center_size(c, Vec2::new(12.0, 10.0));
            p.rect_stroke(r, 1.5, Stroke::new(1.3_f32, fg), egui::StrokeKind::Inside);
            p.line_segment(
                [Pos2::new(r.left() + 2.5, r.center().y - 2.0), Pos2::new(r.left() + 5.0, r.center().y)],
                Stroke::new(1.3_f32, fg),
            );
            p.line_segment(
                [Pos2::new(r.left() + 5.0, r.center().y), Pos2::new(r.left() + 2.5, r.center().y + 2.0)],
                Stroke::new(1.3_f32, fg),
            );
            p.line_segment(
                [Pos2::new(r.left() + 6.5, r.center().y + 2.0), Pos2::new(r.right() - 2.5, r.center().y + 2.0)],
                Stroke::new(1.3_f32, fg),
            );
        }
        ToolbarIcon::Settings => {
            p.circle_stroke(c, 4.5, Stroke::new(1.5_f32, fg));
            p.circle_filled(c, 1.5, fg);
        }
        ToolbarIcon::Search => {
            let sc = Pos2::new(c.x - 1.2, c.y - 1.2);
            p.circle_stroke(sc, 3.8, Stroke::new(1.4_f32, fg));
            p.line_segment(
                [Pos2::new(sc.x + 2.7, sc.y + 2.7), Pos2::new(c.x + 5.2, c.y + 5.2)],
                Stroke::new(1.5_f32, fg),
            );
        }
    }

    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tooltip)
    } else {
        resp.on_hover_text(tooltip)
    }
}
