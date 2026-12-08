use crate::models::db_tree::{ConnectionState, SelectedNode, ServerRuntime};
use crate::models::server::ServerConfig;
use crate::ui::icons::{
    draw_database_icon, draw_schema_icon, draw_server_icon, draw_status_dot, draw_table_icon,
    icon_button, ToolbarIcon,
};
use crate::ui::theme::Palette;
use eframe::egui::{self, Color32, RichText};
use std::collections::HashMap;
use uuid::Uuid;

pub enum ExplorerAction {
    AddServer,
    EditServer(Uuid),
    DeleteServer(Uuid),
    ConnectServer(Uuid),
    CancelConnect(Uuid),
    DisconnectServer(Uuid),
    RefreshServer(Uuid),
    LoadSchemas(Uuid, String),
    LoadSchemaObjects(Uuid, String, String),
    LoadTableDetails(Uuid, String, String, String),
    OpenQueryTool(Uuid, String, Option<String>),
    BackupDatabase(Uuid, String),
    RestoreDatabase(Uuid, String),
    RestoreNewDatabase(Uuid),
    LoadRoles(Uuid),
    OpenChangePassword(Uuid, String),
    OpenCreateRole(Uuid),
    SelectNode(SelectedNode),
}

pub fn render_object_explorer(
    ui: &mut egui::Ui,
    pal: &Palette,
    servers: &[ServerConfig],
    runtimes: &HashMap<Uuid, ServerRuntime>,
    selected: &SelectedNode,
    filter_text: &mut String,
    show_filter: &mut bool,
) -> Vec<ExplorerAction> {
    let mut actions = Vec::new();

    // Header Bar ("Object Explorer" + clean buttons)
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Object Explorer")
                .strong()
                .size(13.0)
                .color(pal.text_primary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icon_button(
                ui,
                ToolbarIcon::QuerySql,
                true,
                pal.accent,
                None,
                "Open Query Tool",
            )
            .clicked()
            {
                match selected {
                    SelectedNode::Database(sid, db)
                    | SelectedNode::Schema(sid, db, _)
                    | SelectedNode::Table(sid, db, _, _)
                    | SelectedNode::View(sid, db, _, _) => {
                        actions.push(ExplorerAction::OpenQueryTool(*sid, db.clone(), None));
                    }
                    SelectedNode::Server(sid) => {
                        if let Some(srv) = servers.iter().find(|s| s.id == *sid) {
                            actions.push(ExplorerAction::OpenQueryTool(
                                *sid,
                                srv.database.clone(),
                                None,
                            ));
                        }
                    }
                    SelectedNode::ServersRoot => {}
                }
            }
            if icon_button(
                ui,
                ToolbarIcon::Search,
                true,
                pal.text_primary,
                if *show_filter {
                    Some(pal.bg_selected)
                } else {
                    None
                },
                "Toggle Filter",
            )
            .clicked()
            {
                *show_filter = !*show_filter;
                if !*show_filter {
                    filter_text.clear();
                }
            }
            if icon_button(
                ui,
                ToolbarIcon::Plus,
                true,
                pal.text_primary,
                None,
                "Add New Server",
            )
            .clicked()
            {
                actions.push(ExplorerAction::AddServer);
            }
        });
    });

    if *show_filter {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(filter_text)
                    .desired_width(ui.available_width() - 28.0)
                    .hint_text("Filter servers, dbs, tables..."),
            );
            if !filter_text.is_empty() && ui.small_button("x").clicked() {
                filter_text.clear();
            }
        });
    }

    ui.separator();

    let filter_lc = filter_text.trim().to_lowercase();

    egui::ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let root_id = ui.make_persistent_id("servers_root_node");
            let root_header = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                root_id,
                true,
            );
            root_header
                .show_header(ui, |ui| {
                    ui.horizontal(|ui| {
                        draw_server_icon(ui, pal.accent);
                        let is_sel = *selected == SelectedNode::ServersRoot;
                        let resp = ui
                            .selectable_label(
                                is_sel,
                                RichText::new(format!("Servers ({})", servers.len())).strong(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if resp.clicked() {
                            actions.push(ExplorerAction::SelectNode(SelectedNode::ServersRoot));
                        }
                        resp.context_menu(|ui| {
                            if ui.button("+ Add New Server...").clicked() {
                                actions.push(ExplorerAction::AddServer);
                                ui.close_menu();
                            }
                        });
                    });
                })
                .body(|ui| {
                    for srv in servers {
                        let srv_matches = filter_lc.is_empty()
                            || srv.name.to_lowercase().contains(&filter_lc)
                            || srv.host.to_lowercase().contains(&filter_lc);

                        let rt = runtimes.get(&srv.id);
                        let state = rt
                            .map(|r| &r.state)
                            .unwrap_or(&ConnectionState::Disconnected);

                        let has_matching_child = if !filter_lc.is_empty() && !srv_matches {
                            rt.map(|r| {
                                r.databases.iter().any(|db| {
                                    db.name.to_lowercase().contains(&filter_lc)
                                        || db.schemas.iter().any(|sc| {
                                            sc.tables
                                                .iter()
                                                .any(|t| t.name.to_lowercase().contains(&filter_lc))
                                        })
                                })
                            })
                            .unwrap_or(false)
                        } else {
                            false
                        };

                        if !srv_matches && !has_matching_child {
                            continue;
                        }

                        render_server_node(ui, pal, srv, rt, state, selected, &filter_lc, &mut actions);
                    }
                });
        });

    actions
}

#[allow(clippy::too_many_arguments)]
fn render_server_node(
    ui: &mut egui::Ui,
    pal: &Palette,
    srv: &ServerConfig,
    rt: Option<&ServerRuntime>,
    state: &ConnectionState,
    selected: &SelectedNode,
    filter_lc: &str,
    actions: &mut Vec<ExplorerAction>,
) {
    let srv_id = ui.make_persistent_id(("server_node", srv.id));
    let mut collapsing =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), srv_id, false);
    if matches!(state, ConnectionState::Connecting) {
        collapsing.set_open(true);
    }

    let dot_color = match state {
        ConnectionState::Connected => pal.success,
        ConnectionState::Connecting => pal.warning,
        ConnectionState::Error(_) => pal.danger,
        ConnectionState::Disconnected => Color32::from_rgb(203, 213, 225),
    };

    let header_res = collapsing.show_header(ui, |ui| {
        ui.horizontal(|ui| {
            draw_status_dot(ui, dot_color);
            draw_server_icon(ui, pal.accent);
            if let Some(rgb) = srv.color_tag {
                let c = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                draw_status_dot(ui, c);
            }
            let is_sel = *selected == SelectedNode::Server(srv.id);
            let label = if srv.ssh.enabled {
                format!("{} [SSH]", srv.name)
            } else {
                srv.name.clone()
            };
            let resp = ui
                .selectable_label(is_sel, RichText::new(label))
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                actions.push(ExplorerAction::SelectNode(SelectedNode::Server(srv.id)));
                if matches!(state, ConnectionState::Disconnected | ConnectionState::Error(_)) {
                    actions.push(ExplorerAction::ConnectServer(srv.id));
                }
            }
            if resp.double_clicked() && matches!(state, ConnectionState::Disconnected) {
                actions.push(ExplorerAction::ConnectServer(srv.id));
            }
            resp.context_menu(|ui| {
                match state {
                    ConnectionState::Connected => {
                        if ui.button("Query Tool").clicked() {
                            actions.push(ExplorerAction::OpenQueryTool(
                                srv.id,
                                srv.database.clone(),
                                None,
                            ));
                            ui.close_menu();
                        }
                        if ui.button("Change User Password...").clicked() {
                            actions.push(ExplorerAction::OpenChangePassword(
                                srv.id,
                                srv.username.clone(),
                            ));
                            ui.close_menu();
                        }
                        if ui.button("Refresh").clicked() {
                            actions.push(ExplorerAction::RefreshServer(srv.id));
                            ui.close_menu();
                        }
                        if ui.button("Disconnect").clicked() {
                            actions.push(ExplorerAction::DisconnectServer(srv.id));
                            ui.close_menu();
                        }
                    }
                    ConnectionState::Connecting => {
                        if ui.button("Stop Connecting").clicked() {
                            actions.push(ExplorerAction::CancelConnect(srv.id));
                            ui.close_menu();
                        }
                    }
                    ConnectionState::Disconnected | ConnectionState::Error(_) => {
                        if ui.button("Connect").clicked() {
                            actions.push(ExplorerAction::ConnectServer(srv.id));
                            ui.close_menu();
                        }
                    }
                }
                ui.separator();
                if ui.button("Properties...").clicked() {
                    actions.push(ExplorerAction::EditServer(srv.id));
                    ui.close_menu();
                }
                if ui.button("Delete Server").clicked() {
                    actions.push(ExplorerAction::DeleteServer(srv.id));
                    ui.close_menu();
                }
            });
        });
    });

    if matches!(state, ConnectionState::Connected) {
        header_res.body(|ui| {
            if let Some(rt) = rt {
                let dbs_id = ui.make_persistent_id(("dbs_group", srv.id));
                let dbs_state = egui::collapsing_header::CollapsingState::load_with_default_open(
                    ui.ctx(),
                    dbs_id,
                    true,
                );
                dbs_state
                    .show_header(ui, |ui| {
                        ui.horizontal(|ui| {
                            draw_database_icon(ui, pal.accent);
                            let resp = ui
                                .add(
                                    egui::Label::new(
                                        RichText::new(format!("Databases ({})", rt.databases.len()))
                                            .color(pal.text_primary),
                                    )
                                    .sense(egui::Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            resp.context_menu(|ui| {
                                if ui.button("Restore Database...").clicked() {
                                    actions.push(ExplorerAction::RestoreNewDatabase(srv.id));
                                    ui.close_menu();
                                }
                                if ui.button("Refresh").clicked() {
                                    actions.push(ExplorerAction::RefreshServer(srv.id));
                                    ui.close_menu();
                                }
                            });
                        });
                    })
                    .body(|ui| {
                        for db in &rt.databases {
                            let db_matches =
                                filter_lc.is_empty() || db.name.to_lowercase().contains(filter_lc);
                            let child_matches = !filter_lc.is_empty()
                                && db.schemas.iter().any(|s| {
                                    s.tables
                                        .iter()
                                        .any(|t| t.name.to_lowercase().contains(filter_lc))
                                });
                            if !db_matches && !child_matches {
                                continue;
                            }

                            let db_node_id =
                                ui.make_persistent_id(("db_node", srv.id, &db.name));
                            let db_collapsing =
                                egui::collapsing_header::CollapsingState::load_with_default_open(
                                    ui.ctx(),
                                    db_node_id,
                                    false,
                                );

                            let db_header = db_collapsing.show_header(ui, |ui| {
                                ui.horizontal(|ui| {
                                    draw_database_icon(ui, pal.warning);
                                    let is_sel = *selected
                                        == SelectedNode::Database(srv.id, db.name.clone());
                                    let resp = ui
                                        .selectable_label(is_sel, &db.name)
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if resp.clicked() {
                                        actions.push(ExplorerAction::SelectNode(
                                            SelectedNode::Database(srv.id, db.name.clone()),
                                        ));
                                        if !db.loaded && !db.loading {
                                            actions.push(ExplorerAction::LoadSchemas(
                                                srv.id,
                                                db.name.clone(),
                                            ));
                                        }
                                    }
                                    resp.context_menu(|ui| {
                                        if ui.button("Query Tool").clicked() {
                                            actions.push(ExplorerAction::OpenQueryTool(
                                                srv.id,
                                                db.name.clone(),
                                                None,
                                            ));
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui.button("Backup...").clicked() {
                                            actions.push(ExplorerAction::BackupDatabase(
                                                srv.id,
                                                db.name.clone(),
                                            ));
                                            ui.close_menu();
                                        }
                                        if ui.button("Restore...").clicked() {
                                            actions.push(ExplorerAction::RestoreDatabase(
                                                srv.id,
                                                db.name.clone(),
                                            ));
                                            ui.close_menu();
                                        }
                                        ui.separator();
                                        if ui.button("Refresh Schemas").clicked() {
                                            actions.push(ExplorerAction::LoadSchemas(
                                                srv.id,
                                                db.name.clone(),
                                            ));
                                            ui.close_menu();
                                        }
                                    });
                                });
                            });

                            db_header.body(|ui| {
                                if db.loading {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(
                                            RichText::new("Loading schemas...")
                                                .color(pal.text_muted),
                                        );
                                    });
                                } else {
                                    let schemas_id = ui.make_persistent_id((
                                        "schemas_group",
                                        srv.id,
                                        &db.name,
                                    ));
                                    let schemas_state =
                                        egui::collapsing_header::CollapsingState::load_with_default_open(
                                            ui.ctx(),
                                            schemas_id,
                                            true,
                                        );
                                    schemas_state
                                        .show_header(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                draw_schema_icon(ui, pal.danger);
                                                ui.label(format!(
                                                    "Schemas ({})",
                                                    db.schemas.len()
                                                ));
                                            });
                                        })
                                        .body(|ui| {
                                            for sc in &db.schemas {
                                                let sc_id = ui.make_persistent_id((
                                                    "schema_node",
                                                    srv.id,
                                                    &db.name,
                                                    &sc.name,
                                                ));
                                                let sc_collapsing =
                                                    egui::collapsing_header::CollapsingState::load_with_default_open(
                                                        ui.ctx(),
                                                        sc_id,
                                                        sc.name == "public",
                                                    );
                                                let sc_header = sc_collapsing.show_header(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        draw_schema_icon(ui, pal.danger);
                                                        let is_sel = *selected
                                                            == SelectedNode::Schema(
                                                                srv.id,
                                                                db.name.clone(),
                                                                sc.name.clone(),
                                                            );
                                                        let resp = ui
                                                            .selectable_label(is_sel, &sc.name)
                                                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                                                        if resp.clicked() {
                                                            actions.push(ExplorerAction::SelectNode(
                                                                SelectedNode::Schema(
                                                                    srv.id,
                                                                    db.name.clone(),
                                                                    sc.name.clone(),
                                                                ),
                                                            ));
                                                            if !sc.loaded && !sc.loading {
                                                                actions.push(
                                                                    ExplorerAction::LoadSchemaObjects(
                                                                        srv.id,
                                                                        db.name.clone(),
                                                                        sc.name.clone(),
                                                                    ),
                                                                );
                                                            }
                                                        }
                                                        resp.context_menu(|ui| {
                                                            if ui.button("Refresh").clicked() {
                                                                actions.push(
                                                                    ExplorerAction::LoadSchemaObjects(
                                                                        srv.id,
                                                                        db.name.clone(),
                                                                        sc.name.clone(),
                                                                    ),
                                                                );
                                                                ui.close_menu();
                                                            }
                                                        });
                                                    });
                                                });

                                                sc_header.body(|ui| {
                                                    if !sc.loaded && !sc.loading {
                                                        actions.push(
                                                            ExplorerAction::LoadSchemaObjects(
                                                                srv.id,
                                                                db.name.clone(),
                                                                sc.name.clone(),
                                                            ),
                                                        );
                                                    }
                                                    if sc.loading {
                                                        ui.horizontal(|ui| {
                                                            ui.spinner();
                                                            ui.label(
                                                                RichText::new("Loading...")
                                                                    .color(pal.text_muted),
                                                            );
                                                        });
                                                    } else {
                                                        render_schema_contents(
                                                            ui,
                                                            pal,
                                                            srv.id,
                                                            &db.name,
                                                            sc,
                                                            selected,
                                                            filter_lc,
                                                            actions,
                                                        );
                                                    }
                                                });
                                            }
                                        });
                                }
                            });
                        }
                    });

                // Login/Group Roles (pgAdmin 4 style)
                let roles_id = ui.make_persistent_id(("roles_group", srv.id));
                let roles_state = egui::collapsing_header::CollapsingState::load_with_default_open(
                    ui.ctx(),
                    roles_id,
                    false,
                );
                let roles_header = roles_state.show_header(ui, |ui| {
                    ui.horizontal(|ui| {
                        draw_status_dot(ui, pal.accent);
                        let lbl = if rt.roles_loaded {
                            format!("Login/Group Roles ({})", rt.roles.len())
                        } else {
                            "Login/Group Roles".to_string()
                        };
                        let resp = ui
                            .add(
                                egui::Label::new(RichText::new(lbl).color(pal.text_primary))
                                    .sense(egui::Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if resp.clicked() && !rt.roles_loaded && !rt.roles_loading {
                            actions.push(ExplorerAction::LoadRoles(srv.id));
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Create User / Role...").clicked() {
                                actions.push(ExplorerAction::OpenCreateRole(srv.id));
                                ui.close_menu();
                            }
                            if ui.button("Refresh Roles").clicked() {
                                actions.push(ExplorerAction::LoadRoles(srv.id));
                                ui.close_menu();
                            }
                        });
                    });
                });
                roles_header.body(|ui| {
                    if !rt.roles_loaded && !rt.roles_loading {
                        actions.push(ExplorerAction::LoadRoles(srv.id));
                    }
                    if rt.roles_loading {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("Loading roles...").color(pal.text_muted));
                        });
                    } else {
                        for role in &rt.roles {
                            let badge = if role.is_superuser {
                                " [super]"
                            } else if !role.can_login {
                                " [nologin]"
                            } else {
                                ""
                            };
                            let resp = ui
                                .selectable_label(false, format!("{}{}", role.name, badge))
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            if resp.double_clicked() {
                                actions.push(ExplorerAction::OpenChangePassword(
                                    srv.id,
                                    role.name.clone(),
                                ));
                            }
                            resp.context_menu(|ui| {
                                if ui.button("Change / Reset Password...").clicked() {
                                    actions.push(ExplorerAction::OpenChangePassword(
                                        srv.id,
                                        role.name.clone(),
                                    ));
                                    ui.close_menu();
                                }
                            });
                        }
                    }
                });
            }
        });
    } else if let ConnectionState::Connecting = state {
        header_res.body(|ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Connecting...").color(pal.warning));
                if ui
                    .add(
                        egui::Button::new(RichText::new("Stop").small().color(Color32::WHITE))
                            .fill(pal.danger),
                    )
                    .clicked()
                {
                    actions.push(ExplorerAction::CancelConnect(srv.id));
                }
            });
        });
    } else if let ConnectionState::Error(err) = state {
        header_res.body(|ui| {
            ui.label(RichText::new(err).color(pal.danger).small());
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn render_schema_contents(
    ui: &mut egui::Ui,
    pal: &Palette,
    server_id: Uuid,
    db_name: &str,
    sc: &crate::models::db_tree::SchemaNode,
    selected: &SelectedNode,
    filter_lc: &str,
    actions: &mut Vec<ExplorerAction>,
) {
    let tables_id = ui.make_persistent_id(("tables_grp", server_id, db_name, &sc.name));
    egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), tables_id, true)
        .show_header(ui, |ui| {
            ui.horizontal(|ui| {
                draw_table_icon(ui, pal.accent);
                ui.label(format!("Tables ({})", sc.tables.len()));
            });
        })
        .body(|ui| {
            for tbl in &sc.tables {
                if !filter_lc.is_empty() && !tbl.name.to_lowercase().contains(filter_lc) {
                    continue;
                }
                let tbl_id = ui.make_persistent_id(("tbl", server_id, db_name, &sc.name, &tbl.name));
                let tbl_header = egui::collapsing_header::CollapsingState::load_with_default_open(
                    ui.ctx(),
                    tbl_id,
                    false,
                )
                .show_header(ui, |ui| {
                    ui.horizontal(|ui| {
                        draw_table_icon(ui, pal.accent);
                        let is_sel = *selected
                            == SelectedNode::Table(
                                server_id,
                                db_name.to_string(),
                                sc.name.clone(),
                                tbl.name.clone(),
                            );
                        let resp = ui
                            .selectable_label(is_sel, &tbl.name)
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if resp.clicked() {
                            actions.push(ExplorerAction::SelectNode(SelectedNode::Table(
                                server_id,
                                db_name.to_string(),
                                sc.name.clone(),
                                tbl.name.clone(),
                            )));
                            if !tbl.columns_loaded {
                                actions.push(ExplorerAction::LoadTableDetails(
                                    server_id,
                                    db_name.to_string(),
                                    sc.name.clone(),
                                    tbl.name.clone(),
                                ));
                            }
                        }
                        if resp.double_clicked() {
                            let sql = format!(
                                "SELECT * FROM \"{}\".\"{}\"\nLIMIT 100;",
                                sc.name, tbl.name
                            );
                            actions.push(ExplorerAction::OpenQueryTool(
                                server_id,
                                db_name.to_string(),
                                Some(sql),
                            ));
                        }
                        resp.context_menu(|ui| {
                            if ui.button("View Top 100 Rows").clicked() {
                                let sql = format!(
                                    "SELECT * FROM \"{}\".\"{}\"\nLIMIT 100;",
                                    sc.name, tbl.name
                                );
                                actions.push(ExplorerAction::OpenQueryTool(
                                    server_id,
                                    db_name.to_string(),
                                    Some(sql),
                                ));
                                ui.close_menu();
                            }
                            if ui.button("Query Tool").clicked() {
                                actions.push(ExplorerAction::OpenQueryTool(
                                    server_id,
                                    db_name.to_string(),
                                    None,
                                ));
                                ui.close_menu();
                            }
                            if ui.button("Copy Table Name").clicked() {
                                ui.ctx()
                                    .copy_text(format!("\"{}\".\"{}\"", sc.name, tbl.name));
                                ui.close_menu();
                            }
                            if ui.button("Refresh Columns").clicked() {
                                actions.push(ExplorerAction::LoadTableDetails(
                                    server_id,
                                    db_name.to_string(),
                                    sc.name.clone(),
                                    tbl.name.clone(),
                                ));
                                ui.close_menu();
                            }
                        });
                    });
                });

                tbl_header.body(|ui| {
                    if !tbl.columns_loaded {
                        ui.label(
                            RichText::new("Click table to load columns...")
                                .color(pal.text_muted)
                                .small(),
                        );
                    } else {
                        let cols_id = ui.make_persistent_id((
                            "cols_grp",
                            server_id,
                            db_name,
                            &sc.name,
                            &tbl.name,
                        ));
                        egui::collapsing_header::CollapsingState::load_with_default_open(
                            ui.ctx(),
                            cols_id,
                            true,
                        )
                        .show_header(ui, |ui| {
                            ui.label(format!("Columns ({})", tbl.columns.len()));
                        })
                        .body(|ui| {
                            for col in &tbl.columns {
                                let pk = if col.is_primary_key { " [PK]" } else { "" };
                                let null_mark = if col.is_nullable { "" } else { " NOT NULL" };
                                ui.label(
                                    RichText::new(format!(
                                        "{}{}  ({}{})",
                                        col.name, pk, col.data_type, null_mark
                                    ))
                                    .size(11.5)
                                    .color(pal.text_muted),
                                );
                            }
                        });

                        if !tbl.indexes.is_empty() {
                            let idx_id = ui.make_persistent_id((
                                "idx_grp",
                                server_id,
                                db_name,
                                &sc.name,
                                &tbl.name,
                            ));
                            egui::collapsing_header::CollapsingState::load_with_default_open(
                                ui.ctx(),
                                idx_id,
                                false,
                            )
                            .show_header(ui, |ui| {
                                ui.label(format!("Indexes ({})", tbl.indexes.len()));
                            })
                            .body(|ui| {
                                for idx in &tbl.indexes {
                                    ui.label(
                                        RichText::new(format!("{} ({})", idx.name, idx.columns))
                                            .size(11.5)
                                            .color(pal.text_muted),
                                    );
                                }
                            });
                        }
                    }
                });
            }
        });

    if !sc.views.is_empty() {
        let views_id = ui.make_persistent_id(("views_grp", server_id, db_name, &sc.name));
        egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            views_id,
            false,
        )
        .show_header(ui, |ui| {
            ui.label(format!("Views ({})", sc.views.len()));
        })
        .body(|ui| {
            for view_name in &sc.views {
                if !filter_lc.is_empty() && !view_name.to_lowercase().contains(filter_lc) {
                    continue;
                }
                let is_sel = *selected
                    == SelectedNode::View(
                        server_id,
                        db_name.to_string(),
                        sc.name.clone(),
                        view_name.clone(),
                    );
                let resp = ui
                    .selectable_label(is_sel, view_name)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.double_clicked() {
                    let sql = format!(
                        "SELECT * FROM \"{}\".\"{}\"\nLIMIT 100;",
                        sc.name, view_name
                    );
                    actions.push(ExplorerAction::OpenQueryTool(
                        server_id,
                        db_name.to_string(),
                        Some(sql),
                    ));
                }
            }
        });
    }
}
