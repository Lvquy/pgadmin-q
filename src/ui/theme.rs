use eframe::egui::{self, Color32, CornerRadius, Pos2, RichText, Stroke, ThemePreference, Visuals};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AppTheme {
    Light,
    Dark,
}

pub struct Palette {
    pub bg_panel: Color32,
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub bg_activity_bar: Color32,
    pub bg_toolbar: Color32,
    pub bg_editor: Color32,
    pub bg_header: Color32,
    pub bg_row_alt: Color32,
    pub bg_selected: Color32,
    pub border: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub success: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub status_bar_bg: Color32,
    pub status_bar_fg: Color32,
}

pub fn palette(theme: AppTheme) -> Palette {
    match theme {
        AppTheme::Light => Palette {
            bg_panel: Color32::from_rgb(255, 255, 255),
            bg_canvas: Color32::from_rgb(244, 246, 249),
            bg_sidebar: Color32::from_rgb(255, 255, 255),
            bg_activity_bar: Color32::from_rgb(242, 244, 247),
            bg_toolbar: Color32::from_rgb(248, 250, 252),
            bg_editor: Color32::from_rgb(255, 255, 255),
            bg_header: Color32::from_rgb(241, 244, 248),
            bg_row_alt: Color32::from_rgb(249, 250, 251),
            bg_selected: Color32::from_rgb(219, 234, 254),
            border: Color32::from_rgb(224, 229, 236),
            text_primary: Color32::from_rgb(30, 41, 59),
            text_muted: Color32::from_rgb(100, 116, 139),
            accent: Color32::from_rgb(51, 103, 145),
            success: Color32::from_rgb(22, 163, 74),
            danger: Color32::from_rgb(220, 38, 38),
            warning: Color32::from_rgb(217, 119, 6),
            status_bar_bg: Color32::from_rgb(33, 37, 43),
            status_bar_fg: Color32::from_rgb(241, 245, 249),
        },
        AppTheme::Dark => Palette {
            bg_panel: Color32::from_rgb(30, 34, 42),
            bg_canvas: Color32::from_rgb(24, 27, 34),
            bg_sidebar: Color32::from_rgb(26, 30, 38),
            bg_activity_bar: Color32::from_rgb(20, 23, 30),
            bg_toolbar: Color32::from_rgb(35, 40, 50),
            bg_editor: Color32::from_rgb(24, 28, 35),
            bg_header: Color32::from_rgb(38, 43, 54),
            bg_row_alt: Color32::from_rgb(28, 32, 40),
            bg_selected: Color32::from_rgb(44, 72, 109),
            border: Color32::from_rgb(55, 62, 75),
            text_primary: Color32::from_rgb(229, 231, 235),
            text_muted: Color32::from_rgb(156, 163, 175),
            accent: Color32::from_rgb(88, 152, 209),
            success: Color32::from_rgb(74, 222, 128),
            danger: Color32::from_rgb(248, 113, 113),
            warning: Color32::from_rgb(251, 191, 36),
            status_bar_bg: Color32::from_rgb(17, 20, 26),
            status_bar_fg: Color32::from_rgb(209, 213, 219),
        },
    }
}

pub fn apply_theme(ctx: &egui::Context, theme: AppTheme) {
    let pal = palette(theme);

    ctx.options_mut(|o| {
        o.theme_preference = match theme {
            AppTheme::Light => ThemePreference::Light,
            AppTheme::Dark => ThemePreference::Dark,
        };
    });

    let mut visuals = match theme {
        AppTheme::Light => Visuals::light(),
        AppTheme::Dark => Visuals::dark(),
    };

    visuals.panel_fill = pal.bg_panel;
    visuals.window_fill = pal.bg_panel;
    visuals.extreme_bg_color = pal.bg_editor;
    visuals.faint_bg_color = pal.bg_row_alt;
    visuals.selection.bg_fill = pal.bg_selected;
    visuals.selection.stroke = Stroke::new(1.0_f32, pal.accent);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.widgets.inactive.bg_fill = if theme == AppTheme::Light {
        Color32::from_rgb(248, 250, 252)
    } else {
        Color32::from_rgb(40, 45, 56)
    };
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.widgets.hovered.bg_fill = if theme == AppTheme::Light {
        Color32::from_rgb(239, 246, 255)
    } else {
        Color32::from_rgb(52, 60, 74)
    };
    visuals.widgets.inactive.corner_radius = CornerRadius::same(4);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(4);
    visuals.widgets.active.corner_radius = CornerRadius::same(4);
    visuals.window_corner_radius = CornerRadius::same(6);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.indent = 13.0;
    ctx.set_style(style);
}

/// pgAdmin 4 style flat tab with a crisp 2px bottom accent underline when selected.
pub fn pgadmin_tab(
    ui: &mut egui::Ui,
    selected: bool,
    label: &str,
    pal: &Palette,
) -> egui::Response {
    let text = if selected {
        RichText::new(label).strong().size(12.5).color(pal.accent)
    } else {
        RichText::new(label).size(12.5).color(pal.text_muted)
    };
    let resp = ui.add(
        egui::Button::new(text)
            .frame(false)
            .min_size(egui::vec2(0.0, 26.0)),
    );
    if selected {
        let r = resp.rect;
        ui.painter().line_segment(
            [Pos2::new(r.left(), r.bottom()), Pos2::new(r.right(), r.bottom())],
            Stroke::new(2.0_f32, pal.accent),
        );
    } else if resp.hovered() {
        let r = resp.rect;
        ui.painter().line_segment(
            [Pos2::new(r.left(), r.bottom()), Pos2::new(r.right(), r.bottom())],
            Stroke::new(1.5_f32, pal.border),
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
