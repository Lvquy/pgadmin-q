use crate::models::db_tree::{ConnectionState, ServerRuntime};
use crate::models::server::ServerConfig;
use crate::services::pg_client::RawServerStats;
use crate::ui::icons::draw_status_dot;
use crate::ui::theme::Palette;
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, TextureHandle, Vec2};
use std::collections::{HashMap, VecDeque};
use std::time::Instant;
use uuid::Uuid;

const MAX_POINTS: usize = 60;

#[derive(Clone, Default)]
pub struct MetricsPoint {
    pub sess_total: f32,
    pub sess_active: f32,
    pub sess_idle: f32,
    pub tps_total: f32,
    pub tps_commit: f32,
    pub tps_rollback: f32,
    pub tup_ins: f32,
    pub tup_upd: f32,
    pub tup_del: f32,
    pub tup_fetched: f32,
    pub tup_returned: f32,
    pub blk_read: f32,
    pub blk_hit: f32,
}

pub struct ServerMetricsHistory {
    pub prev_raw: Option<(RawServerStats, Instant)>,
    pub points: VecDeque<MetricsPoint>,
    pub last_poll: Option<Instant>,
    pub polling: bool,
}

impl Default for ServerMetricsHistory {
    fn default() -> Self {
        Self {
            prev_raw: None,
            points: VecDeque::with_capacity(MAX_POINTS),
            last_poll: None,
            polling: false,
        }
    }
}

impl ServerMetricsHistory {
    pub fn push_raw(&mut self, raw: RawServerStats) {
        let now = Instant::now();
        let pt = if let Some((prev, prev_t)) = &self.prev_raw {
            let dt = now.duration_since(*prev_t).as_secs_f32().max(0.5);
            let commit_r = ((raw.xact_commit - prev.xact_commit).max(0) as f32) / dt;
            let roll_r = ((raw.xact_rollback - prev.xact_rollback).max(0) as f32) / dt;
            MetricsPoint {
                sess_total: raw.sessions_total,
                sess_active: raw.sessions_active,
                sess_idle: raw.sessions_idle,
                tps_total: commit_r + roll_r,
                tps_commit: commit_r,
                tps_rollback: roll_r,
                tup_ins: ((raw.tup_inserted - prev.tup_inserted).max(0) as f32) / dt,
                tup_upd: ((raw.tup_updated - prev.tup_updated).max(0) as f32) / dt,
                tup_del: ((raw.tup_deleted - prev.tup_deleted).max(0) as f32) / dt,
                tup_fetched: ((raw.tup_fetched - prev.tup_fetched).max(0) as f32) / dt,
                tup_returned: ((raw.tup_returned - prev.tup_returned).max(0) as f32) / dt,
                blk_read: ((raw.blks_read - prev.blks_read).max(0) as f32) / dt,
                blk_hit: ((raw.blks_hit - prev.blks_hit).max(0) as f32) / dt,
            }
        } else {
            MetricsPoint {
                sess_total: raw.sessions_total,
                sess_active: raw.sessions_active,
                sess_idle: raw.sessions_idle,
                ..Default::default()
            }
        };

        self.prev_raw = Some((raw, now));
        if self.points.len() >= MAX_POINTS {
            self.points.pop_front();
        }
        self.points.push_back(pt);
        self.polling = false;
    }
}

pub enum DashboardAction {
    ConnectServer(Uuid),
    CancelConnect(Uuid),
    DisconnectServer(Uuid),
    OpenQueryTool(Uuid, String),
}

pub fn render_dashboard(
    ui: &mut egui::Ui,
    pal: &Palette,
    logo_tex: Option<&TextureHandle>,
    servers: &[ServerConfig],
    runtimes: &HashMap<Uuid, ServerRuntime>,
    active_server_id: Option<Uuid>,
    metrics: &HashMap<Uuid, ServerMetricsHistory>,
) -> Option<DashboardAction> {
    let mut action = None;

    let connected_server = active_server_id
        .and_then(|id| {
            let rt = runtimes.get(&id)?;
            if matches!(rt.state, ConnectionState::Connected) {
                servers.iter().find(|s| s.id == id)
            } else {
                None
            }
        })
        .or_else(|| {
            servers.iter().find(|s| {
                runtimes
                    .get(&s.id)
                    .map(|r| matches!(r.state, ConnectionState::Connected))
                    .unwrap_or(false)
            })
        });

    egui::Frame::NONE
        .fill(pal.bg_canvas)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                if let Some(srv) = connected_server {
                    let rt = runtimes.get(&srv.id);
                    let ver_short = rt
                        .and_then(|r| r.pg_version.as_deref())
                        .and_then(|v| v.split(',').next())
                        .unwrap_or("PostgreSQL");

                    // Compact header bar for active server
                    ui.horizontal(|ui| {
                        draw_status_dot(ui, pal.success);
                        ui.label(
                            RichText::new(format!("Activity — {} ({})", srv.name, ver_short))
                                .strong()
                                .size(13.5)
                                .color(pal.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Disconnect").clicked() {
                                action = Some(DashboardAction::DisconnectServer(srv.id));
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Query Tool").color(Color32::WHITE),
                                    )
                                    .fill(pal.accent),
                                )
                                .clicked()
                            {
                                action = Some(DashboardAction::OpenQueryTool(
                                    srv.id,
                                    srv.database.clone(),
                                ));
                            }
                        });
                    });
                    ui.add_space(8.0);

                    let hist = metrics.get(&srv.id);
                    let pts: Vec<MetricsPoint> = hist
                        .map(|h| h.points.iter().cloned().collect())
                        .unwrap_or_default();

                    let blue = Color32::from_rgb(31, 119, 180);
                    let orange = Color32::from_rgb(255, 127, 14);
                    let green = Color32::from_rgb(44, 160, 44);

                    // Row 1: 2 Charts (Server sessions, Transactions per second)
                    ui.columns(2, |cols| {
                        render_chart_card(
                            &mut cols[0],
                            pal,
                            "Server sessions",
                            &[
                                ("Total", blue, pts.iter().map(|p| p.sess_total).collect()),
                                ("Active", orange, pts.iter().map(|p| p.sess_active).collect()),
                                ("Idle", green, pts.iter().map(|p| p.sess_idle).collect()),
                            ],
                        );
                        render_chart_card(
                            &mut cols[1],
                            pal,
                            "Transactions per second",
                            &[
                                ("Transactions", blue, pts.iter().map(|p| p.tps_total).collect()),
                                ("Commits", orange, pts.iter().map(|p| p.tps_commit).collect()),
                                ("Rollbacks", green, pts.iter().map(|p| p.tps_rollback).collect()),
                            ],
                        );
                    });

                    ui.add_space(10.0);

                    // Row 2: 3 Charts (Tuples in, Tuples out, Block I/O)
                    ui.columns(3, |cols| {
                        render_chart_card(
                            &mut cols[0],
                            pal,
                            "Tuples in",
                            &[
                                ("Inserts", blue, pts.iter().map(|p| p.tup_ins).collect()),
                                ("Updates", orange, pts.iter().map(|p| p.tup_upd).collect()),
                                ("Deletes", green, pts.iter().map(|p| p.tup_del).collect()),
                            ],
                        );
                        render_chart_card(
                            &mut cols[1],
                            pal,
                            "Tuples out",
                            &[
                                ("Fetched", blue, pts.iter().map(|p| p.tup_fetched).collect()),
                                ("Returned", orange, pts.iter().map(|p| p.tup_returned).collect()),
                            ],
                        );
                        render_chart_card(
                            &mut cols[2],
                            pal,
                            "Block I/O",
                            &[
                                ("Reads", blue, pts.iter().map(|p| p.blk_read).collect()),
                                ("Hits", orange, pts.iter().map(|p| p.blk_hit).collect()),
                            ],
                        );
                    });

                    ui.add_space(12.0);
                } else {
                    // Compact Welcome Card when no server is connected
                    egui::Frame::NONE
                        .fill(pal.bg_panel)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::same(16))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                if let Some(tex) = logo_tex {
                                    ui.add(
                                        egui::Image::new(tex)
                                            .fit_to_exact_size(egui::vec2(48.0, 48.0))
                                            .corner_radius(8.0),
                                    );
                                    ui.add_space(12.0);
                                }
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new("pgAdmin Q")
                                            .size(22.0)
                                            .strong()
                                            .color(pal.accent),
                                    );
                                    ui.label(
                                        RichText::new(
                                            "Connect to a server in Object Explorer (or use '+' on the left) to view live activity charts.",
                                        )
                                        .size(12.5)
                                        .color(pal.text_muted),
                                    );
                                });
                            });
                        });

                    ui.add_space(12.0);
                }

                // Compact Servers List Card
                egui::Frame::NONE
                    .fill(pal.bg_panel)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(format!("Servers ({})", servers.len()))
                                .strong()
                                .size(13.0)
                                .color(pal.text_primary),
                        );
                        ui.separator();
                        ui.add_space(6.0);

                        if servers.is_empty() {
                            ui.label(
                                RichText::new("No servers yet. Click '+' in the sidebar to add one.")
                                    .color(pal.text_muted),
                            );
                        } else {
                            egui::Grid::new("dashboard_servers_grid")
                                .num_columns(5)
                                .spacing([18.0, 8.0])
                                .striped(true)
                                .show(ui, |ui| {
                                    ui.label(RichText::new("Name").strong().color(pal.text_muted));
                                    ui.label(RichText::new("Endpoint").strong().color(pal.text_muted));
                                    ui.label(RichText::new("Tunnel").strong().color(pal.text_muted));
                                    ui.label(RichText::new("Status").strong().color(pal.text_muted));
                                    ui.label(RichText::new("Actions").strong().color(pal.text_muted));
                                    ui.end_row();

                                    for srv in servers {
                                        let rt = runtimes.get(&srv.id);
                                        let state = rt
                                            .map(|r| &r.state)
                                            .unwrap_or(&ConnectionState::Disconnected);

                                        ui.label(RichText::new(&srv.name).strong().color(pal.text_primary));
                                        ui.label(format!(
                                            "{}@{}:{}/{}",
                                            srv.username, srv.host, srv.port, srv.database
                                        ));
                                        ui.label(if srv.ssh.enabled {
                                            format!("SSH: {}", srv.ssh.host)
                                        } else {
                                            "Direct".to_string()
                                        });

                                        ui.horizontal(|ui| match state {
                                            ConnectionState::Connected => {
                                                draw_status_dot(ui, pal.success);
                                                ui.label(RichText::new("Connected").color(pal.success));
                                            }
                                            ConnectionState::Connecting => {
                                                ui.spinner();
                                                ui.label(RichText::new("Connecting...").color(pal.warning));
                                            }
                                            ConnectionState::Error(err) => {
                                                draw_status_dot(ui, pal.danger);
                                                ui.label(RichText::new("Error").color(pal.danger))
                                                    .on_hover_text(err);
                                            }
                                            ConnectionState::Disconnected => {
                                                draw_status_dot(ui, pal.text_muted);
                                                ui.label(RichText::new("Disconnected").color(pal.text_muted));
                                            }
                                        });

                                        ui.horizontal(|ui| match state {
                                            ConnectionState::Connected => {
                                                if ui.button("Query Tool").clicked() {
                                                    action = Some(DashboardAction::OpenQueryTool(
                                                        srv.id,
                                                        srv.database.clone(),
                                                    ));
                                                }
                                                if ui.button("Disconnect").clicked() {
                                                    action = Some(DashboardAction::DisconnectServer(srv.id));
                                                }
                                            }
                                            ConnectionState::Connecting => {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("Stop").color(Color32::WHITE),
                                                        )
                                                        .fill(pal.danger),
                                                    )
                                                    .clicked()
                                                {
                                                    action = Some(DashboardAction::CancelConnect(srv.id));
                                                }
                                            }
                                            ConnectionState::Disconnected | ConnectionState::Error(_) => {
                                                if ui.button("Connect").clicked() {
                                                    action = Some(DashboardAction::ConnectServer(srv.id));
                                                }
                                            }
                                        });
                                        ui.end_row();
                                    }
                                });
                        }
                    });
            });
        });

    action
}

fn render_chart_card(
    ui: &mut egui::Ui,
    pal: &Palette,
    title: &str,
    series: &[(&str, Color32, Vec<f32>)],
) {
    egui::Frame::NONE
        .fill(pal.bg_panel)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            // Header: Title + Colored Legend Squares
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).strong().size(12.5).color(pal.text_primary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (name, color, _) in series.iter().rev() {
                        ui.label(RichText::new(*name).size(11.0).color(pal.text_muted));
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(9.0), egui::Sense::hover());
                        ui.painter().rect_filled(r, 1.5, *color);
                    }
                });
            });

            ui.add_space(6.0);

            // Chart Canvas
            let chart_h = 130.0;
            let avail_w = ui.available_width().max(120.0);
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(avail_w, chart_h), egui::Sense::hover());

            let p = ui.painter();
            let left_pad = 36.0;
            let right_pad = 6.0;
            let top_pad = 6.0;
            let bot_pad = 8.0;
            let plot = Rect::from_min_max(
                Pos2::new(rect.left() + left_pad, rect.top() + top_pad),
                Pos2::new(rect.right() - right_pad, rect.bottom() - bot_pad),
            );

            // Compute max Y across all series
            let mut max_y = 0.0_f32;
            for (_, _, vals) in series {
                for &v in vals {
                    if v > max_y {
                        max_y = v;
                    }
                }
            }
            let nice_max = nice_ceil(max_y);

            // Horizontal gridlines & Y-axis labels (3 levels: 0, mid, max)
            for step in 0..=2 {
                let frac = step as f32 / 2.0;
                let y = plot.bottom() - frac * plot.height();
                p.line_segment(
                    [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
                    Stroke::new(1.0_f32, pal.border),
                );
                let val = nice_max * frac;
                p.text(
                    Pos2::new(plot.left() - 6.0, y),
                    egui::Align2::RIGHT_CENTER,
                    format_compact_num(val),
                    egui::FontId::proportional(10.5),
                    pal.text_muted,
                );
            }

            // Plot each series polyline
            for (_, color, vals) in series {
                if vals.len() < 2 {
                    continue;
                }
                let n = vals.len();
                let start_offset = MAX_POINTS.saturating_sub(n);
                let points: Vec<Pos2> = vals
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| {
                        let x_frac = (start_offset + i) as f32 / (MAX_POINTS - 1) as f32;
                        let y_frac = (v / nice_max).clamp(0.0, 1.0);
                        Pos2::new(
                            plot.left() + x_frac * plot.width(),
                            plot.bottom() - y_frac * plot.height(),
                        )
                    })
                    .collect();
                p.add(egui::Shape::line(points, Stroke::new(1.5_f32, *color)));
            }
        });
}

fn nice_ceil(v: f32) -> f32 {
    if v <= 1.0 {
        return 5.0;
    }
    let exp = v.log10().floor();
    let base = 10.0_f32.powf(exp);
    let frac = v / base;
    let nice = if frac <= 1.5 {
        1.5
    } else if frac <= 2.0 {
        2.0
    } else if frac <= 5.0 {
        5.0
    } else {
        10.0
    };
    (nice * base).max(5.0)
}

fn format_compact_num(v: f32) -> String {
    if v >= 1_000_000.0 {
        format!("{:.1}M", v / 1_000_000.0)
    } else if v >= 1_000.0 {
        format!("{:.0}K", v / 1_000.0)
    } else {
        format!("{:.0}", v)
    }
}
