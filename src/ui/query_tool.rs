use crate::models::query::{OutputSubTab, QueryHistoryItem, QuerySubTab, QueryTabState};
use crate::ui::data_grid::{render_data_output, DataGridAction};
use crate::ui::icons::{draw_database_icon, icon_button, ToolbarIcon};
use crate::ui::theme::{pgadmin_tab, Palette};
use eframe::egui::{self, Color32, FontId, Pos2, RichText, Stroke, TextFormat};
use uuid::Uuid;

pub enum QueryToolAction {
    Execute(Uuid, String),
    Cancel(Uuid),
    ChangeDatabase(Uuid, String),
    SaveGridChanges(Uuid),
}

pub struct AutocompleteSchemaContext {
    pub tables: Vec<String>,
    pub columns: Vec<String>,
}

pub fn render_query_tool(
    ui: &mut egui::Ui,
    tab: &mut QueryTabState,
    available_databases: &[String],
    ac_ctx: &AutocompleteSchemaContext,
    history: &[QueryHistoryItem],
    pal: &Palette,
    editor_font_size: f32,
) -> Option<QueryToolAction> {
    let mut action = None;

    // 1. Connection Selector Bar (pgAdmin 4 style)
    ui.horizontal(|ui| {
        draw_database_icon(ui, pal.accent);
        let current_label = tab.tab_title();
        egui::ComboBox::from_id_salt(("query_db_select", tab.id))
            .selected_text(current_label)
            .width(290.0)
            .show_ui(ui, |ui| {
                for db_name in available_databases {
                    let selected = *db_name == tab.database;
                    if ui.selectable_label(selected, db_name).clicked() && !selected {
                        action = Some(QueryToolAction::ChangeDatabase(tab.id, db_name.clone()));
                    }
                }
            });
    });

    ui.add_space(4.0);

    // 2. Query Toolbar (flat pgAdmin 4 bar with crisp vector icons)
    egui::Frame::NONE
        .fill(pal.bg_toolbar)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(3.0)
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if icon_button(
                    ui,
                    ToolbarIcon::Open,
                    true,
                    pal.text_primary,
                    None,
                    "Open SQL file",
                )
                .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("SQL", &["sql", "txt"])
                        .pick_file()
                    {
                        if let Ok(content) = std::fs::read_to_string(&path) {
                            tab.sql_text = content;
                            tab.file_path = Some(path.display().to_string());
                            tab.dirty = false;
                        }
                    }
                }

                if icon_button(
                    ui,
                    ToolbarIcon::Save,
                    true,
                    pal.text_primary,
                    None,
                    "Save SQL file",
                )
                .clicked()
                {
                    let target_path = if let Some(p) = &tab.file_path {
                        Some(std::path::PathBuf::from(p))
                    } else {
                        rfd::FileDialog::new()
                            .set_file_name("query.sql")
                            .add_filter("SQL", &["sql"])
                            .save_file()
                    };
                    if let Some(path) = target_path {
                        if std::fs::write(&path, &tab.sql_text).is_ok() {
                            tab.file_path = Some(path.display().to_string());
                            tab.dirty = false;
                        }
                    }
                }

                ui.separator();

                // Row Limit Selector
                let limit_label = match tab.row_limit {
                    None => "No limit".to_string(),
                    Some(n) => format!("Limit: {n}"),
                };
                egui::ComboBox::from_id_salt(("row_limit_combo", tab.id))
                    .selected_text(limit_label)
                    .width(96.0)
                    .show_ui(ui, |ui| {
                        for opt in [None, Some(100), Some(500), Some(1000), Some(5000)] {
                            let lbl = match opt {
                                None => "No limit".to_string(),
                                Some(n) => format!("{n} rows"),
                            };
                            ui.selectable_value(&mut tab.row_limit, opt, lbl);
                        }
                    });

                ui.separator();

                // Stop ■ Icon Button
                if icon_button(
                    ui,
                    ToolbarIcon::Stop,
                    tab.running,
                    if tab.running {
                        Color32::WHITE
                    } else {
                        pal.text_muted
                    },
                    if tab.running { Some(pal.danger) } else { None },
                    "Stop running query",
                )
                .clicked()
                {
                    action = Some(QueryToolAction::Cancel(tab.id));
                }

                // Play ▶ Icon Button (Cmd+Enter or F5)
                let run_shortcut = ui.input(|i| {
                    (i.modifiers.command && i.key_pressed(egui::Key::Enter))
                        || i.key_pressed(egui::Key::F5)
                });

                let play_clicked = icon_button(
                    ui,
                    ToolbarIcon::Play,
                    !tab.running,
                    Color32::WHITE,
                    Some(if tab.running { pal.text_muted } else { pal.accent }),
                    "Execute query (Cmd+Enter or F5)",
                )
                .clicked();

                if !tab.running && (play_clicked || run_shortcut) {
                    let sql_to_run = selected_or_all_sql(tab);
                    if !sql_to_run.trim().is_empty() {
                        action = Some(QueryToolAction::Execute(tab.id, sql_to_run));
                    }
                }

                ui.separator();

                if icon_button(
                    ui,
                    ToolbarIcon::Clear,
                    !tab.running,
                    pal.text_muted,
                    None,
                    "Clear editor",
                )
                .clicked()
                {
                    tab.sql_text.clear();
                    tab.dirty = true;
                }

                if tab.running {
                    ui.add_space(6.0);
                    ui.spinner();
                    ui.label(RichText::new("Executing...").color(pal.warning));
                }
            });
        });

    ui.add_space(4.0);

    // 3. Split Area: Top (Query / History) and Bottom (Data Output / Messages)
    let available_h = ui.available_height();
    let editor_h = (available_h * 0.40).max(140.0);

    // Top Sub-tabs: Query | Query History (underlined style)
    ui.horizontal(|ui| {
        if pgadmin_tab(ui, tab.active_query_tab == QuerySubTab::Query, "Query", pal).clicked() {
            tab.active_query_tab = QuerySubTab::Query;
        }
        ui.add_space(8.0);
        if pgadmin_tab(
            ui,
            tab.active_query_tab == QuerySubTab::History,
            &format!("Query History ({})", history.len()),
            pal,
        )
        .clicked()
        {
            tab.active_query_tab = QuerySubTab::History;
        }
    });

    egui::Frame::NONE
        .fill(pal.bg_editor)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .show(ui, |ui| {
            ui.set_min_height(editor_h);
            ui.set_max_height(editor_h);
            match tab.active_query_tab {
                QuerySubTab::Query => {
                    render_sql_editor(ui, tab, ac_ctx, pal, editor_font_size);
                }
                QuerySubTab::History => {
                    render_query_history(ui, tab, history, pal);
                }
            }
        });

    ui.add_space(6.0);

    // Bottom Output Sub-tabs: Data Output | Messages (underlined style)
    ui.horizontal(|ui| {
        if pgadmin_tab(
            ui,
            tab.active_output_tab == OutputSubTab::DataOutput,
            "Data Output",
            pal,
        )
        .clicked()
        {
            tab.active_output_tab = OutputSubTab::DataOutput;
        }
        ui.add_space(8.0);
        if pgadmin_tab(
            ui,
            tab.active_output_tab == OutputSubTab::Messages,
            "Messages",
            pal,
        )
        .clicked()
        {
            tab.active_output_tab = OutputSubTab::Messages;
        }
    });
    ui.separator();

    egui::Frame::NONE
        .fill(pal.bg_panel)
        .show(ui, |ui| match tab.active_output_tab {
            OutputSubTab::DataOutput => {
                if let Some(DataGridAction::SaveChanges(_, tid)) =
                    render_data_output(ui, tab, pal)
                {
                    action = Some(QueryToolAction::SaveGridChanges(tid));
                }
            }
            OutputSubTab::Messages => {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if let Some(res) = &tab.result {
                        let color = if res.is_error {
                            pal.danger
                        } else {
                            pal.text_primary
                        };
                        ui.label(RichText::new(&res.message).monospace().color(color));
                    } else {
                        ui.label(RichText::new("No messages yet.").color(pal.text_muted));
                    }
                });
            }
        });

    action
}

fn selected_or_all_sql(tab: &QueryTabState) -> String {
    if let Some((start, end)) = tab.selection_range {
        if start != end {
            let (lo, hi) = if start < end { (start, end) } else { (end, start) };
            let chars: Vec<char> = tab.sql_text.chars().collect();
            if hi <= chars.len() {
                return chars[lo..hi].iter().collect();
            }
        }
    }
    tab.sql_text.clone()
}

#[derive(Clone)]
struct Suggestion {
    label: String,
    kind: &'static str,
}

fn compute_sql_suggestions(
    sql_before_cursor: &str,
    prefix: &str,
    ac_ctx: &AutocompleteSchemaContext,
) -> Vec<Suggestion> {
    let prefix_lc = prefix.to_lowercase();
    let before_prefix = &sql_before_cursor[..sql_before_cursor.len().saturating_sub(prefix.len())];
    let tokens: Vec<String> = before_prefix
        .split_whitespace()
        .map(|s| s.to_uppercase())
        .collect();
    let last_kw = tokens.last().map(|s| s.as_str()).unwrap_or("");
    let prev_kw = if tokens.len() >= 2 {
        tokens[tokens.len() - 2].as_str()
    } else {
        ""
    };

    let mut items: Vec<Suggestion> = Vec::new();

    // Context 1: After FROM / JOIN / INTO / UPDATE -> Tables first
    if matches!(last_kw, "FROM" | "JOIN" | "INTO" | "UPDATE") {
        for t in &ac_ctx.tables {
            items.push(Suggestion {
                label: t.clone(),
                kind: "table",
            });
        }
    }

    // Context 2: After SELECT / WHERE / AND / OR / SET / ON / BY -> Columns + clause keywords
    if matches!(
        last_kw,
        "SELECT" | "WHERE" | "AND" | "OR" | "SET" | "ON" | "BY" | "HAVING"
    ) {
        for c in &ac_ctx.columns {
            items.push(Suggestion {
                label: c.clone(),
                kind: "col",
            });
        }
    }

    // Context 3: After a table name following FROM (e.g. "SELECT * FROM product_product ") -> next clauses!
    let after_from_table = prev_kw == "FROM"
        || (tokens.iter().any(|t| t == "FROM") && !matches!(last_kw, "FROM" | "JOIN" | "WHERE" | "AND" | "OR"));

    let mut kw_list: Vec<&str> = Vec::new();
    if tokens.is_empty() {
        kw_list.extend_from_slice(&[
            "SELECT",
            "SELECT * FROM ",
            "INSERT INTO ",
            "UPDATE ",
            "DELETE FROM ",
            "WITH ",
            "CREATE TABLE ",
            "EXPLAIN ANALYZE ",
        ]);
    } else if last_kw == "WHERE" {
        kw_list.extend_from_slice(&[
            "AND",
            "OR",
            "NOT",
            "IN",
            "IS NULL",
            "IS NOT NULL",
            "ILIKE",
            "LIKE",
            "BETWEEN",
            "EXISTS",
            "ORDER BY",
            "GROUP BY",
            "LIMIT",
        ]);
    } else if last_kw == "ORDER" || last_kw == "GROUP" {
        kw_list.extend_from_slice(&["BY"]);
    } else if prev_kw == "ORDER" && last_kw == "BY" {
        kw_list.extend_from_slice(&["ASC", "DESC", "NULLS LAST", "NULLS FIRST", "LIMIT", "OFFSET"]);
    } else if prev_kw == "GROUP" && last_kw == "BY" {
        kw_list.extend_from_slice(&["HAVING", "ORDER BY", "LIMIT"]);
    } else if after_from_table {
        kw_list.extend_from_slice(&[
            "WHERE",
            "ORDER BY",
            "GROUP BY",
            "LIMIT",
            "OFFSET",
            "INNER JOIN",
            "LEFT JOIN",
            "RIGHT JOIN",
            "HAVING",
            "RETURNING",
            "AND",
            "OR",
            "ASC",
            "DESC",
            "IS NULL",
            "IS NOT NULL",
            "ILIKE",
            "IN",
        ]);
    } else {
        kw_list.extend_from_slice(&[
            "SELECT",
            "FROM",
            "WHERE",
            "ORDER BY",
            "GROUP BY",
            "HAVING",
            "LIMIT",
            "OFFSET",
            "INNER JOIN",
            "LEFT JOIN",
            "ON",
            "AS",
            "DISTINCT",
            "COUNT(*)",
            "SUM(",
            "AVG(",
            "MIN(",
            "MAX(",
            "AND",
            "OR",
            "NOT",
            "IN",
            "IS NULL",
            "IS NOT NULL",
            "LIKE",
            "ILIKE",
            "BETWEEN",
            "INSERT INTO",
            "VALUES",
            "UPDATE",
            "SET",
            "DELETE FROM",
            "RETURNING",
            "ASC",
            "DESC",
            "CASE WHEN",
            "COALESCE(",
            "NOW()",
        ]);
    }

    for kw in kw_list {
        items.push(Suggestion {
            label: kw.to_string(),
            kind: "kw",
        });
    }

    // Filter by prefix
    let mut filtered: Vec<Suggestion> = if prefix_lc.is_empty() {
        // Only show automatic suggestions without prefix when right after FROM/WHERE/ORDER BY/GROUP BY or space after table
        if matches!(last_kw, "FROM" | "JOIN" | "WHERE" | "ORDER" | "GROUP" | "BY") {
            items
        } else {
            Vec::new()
        }
    } else {
        items
            .into_iter()
            .filter(|s| s.label.to_lowercase().starts_with(&prefix_lc) && s.label.to_lowercase() != prefix_lc)
            .collect()
    };

    // Deduplicate preserving order
    let mut seen = std::collections::HashSet::new();
    filtered.retain(|s| seen.insert(s.label.to_lowercase()));
    filtered.truncate(10);
    filtered
}

fn render_sql_editor(
    ui: &mut egui::Ui,
    tab: &mut QueryTabState,
    ac_ctx: &AutocompleteSchemaContext,
    pal: &Palette,
    font_size: f32,
) {
    let line_count = tab.sql_text.lines().count().max(1);
    let accent = pal.accent;
    let text_color = pal.text_primary;
    let muted = pal.text_muted;

    let editor_id = ui.make_persistent_id(("sql_text_edit", tab.id));

    // Intercept Tab / Up / Down / Esc BEFORE TextEdit consumes them
    let mut ac_accept_key = false;
    let mut ac_move: i32 = 0;
    if tab.ac_visible && !tab.ac_dismissed {
        ui.ctx().input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, egui::Key::Tab) {
                ac_accept_key = true;
            }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                ac_move += 1;
            }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                ac_move -= 1;
            }
            if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                tab.ac_dismissed = true;
            }
        });
    }

    let mut editor_focused = false;

    egui::ScrollArea::vertical()
        .id_salt(("sql_editor_scroll", tab.id))
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let mut gutter = String::new();
                for i in 1..=line_count {
                    gutter.push_str(&format!("{i:>3}\n"));
                }
                ui.add(
                    egui::Label::new(
                        RichText::new(gutter)
                            .font(FontId::monospace(font_size))
                            .color(muted),
                    )
                    .selectable(false),
                );

                ui.separator();

                let mut layouter = |ui: &egui::Ui, string: &str, wrap_width: f32| {
                    let mut job = highlight_sql(string, font_size, text_color, accent, muted);
                    job.wrap.max_width = wrap_width;
                    ui.fonts(|f| f.layout_job(job))
                };

                let output = egui::TextEdit::multiline(&mut tab.sql_text)
                    .id(editor_id)
                    .font(FontId::monospace(font_size))
                    .desired_width(ui.available_width())
                    .desired_rows(12)
                    .frame(false)
                    .lock_focus(true)
                    .layouter(&mut layouter)
                    .show(ui);

                if output.response.changed() {
                    tab.dirty = true;
                    tab.ac_dismissed = false;
                    tab.ac_selected_idx = 0;
                }
                editor_focused = output.response.has_focus();
                if let Some(cursor_range) = output.cursor_range {
                    let a = cursor_range.primary.ccursor.index;
                    let b = cursor_range.secondary.ccursor.index;
                    tab.selection_range = Some((a, b));
                    if editor_focused {
                        tab.last_cursor_idx = a;
                        let cursor_rect = output.galley.pos_from_cursor(&cursor_range.primary);
                        let pos = output.galley_pos + cursor_rect.left_bottom().to_vec2();
                        tab.last_cursor_pos = Some([pos.x, pos.y]);
                    }
                }
            });
        });

    // Context-Aware SQL Autocomplete Popup
    let mut next_visible = false;
    if let Some([px, py]) = tab.last_cursor_pos {
        if !tab.ac_dismissed && (editor_focused || tab.ac_visible) {
            let char_idx = tab.last_cursor_idx.min(tab.sql_text.chars().count());
            let byte_idx: usize = tab
                .sql_text
                .chars()
                .take(char_idx)
                .map(|c| c.len_utf8())
                .sum();
            let before_cursor = &tab.sql_text[..byte_idx];
            let prefix: String = before_cursor
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect::<String>()
                .chars()
                .rev()
                .collect();

            let suggestions = compute_sql_suggestions(before_cursor, &prefix, ac_ctx);

            if !suggestions.is_empty() {
                next_visible = true;
                let len = suggestions.len() as i32;
                if ac_move != 0 {
                    let cur = tab.ac_selected_idx as i32;
                    tab.ac_selected_idx = ((cur + ac_move).rem_euclid(len)) as usize;
                }
                if tab.ac_selected_idx >= suggestions.len() {
                    tab.ac_selected_idx = 0;
                }

                let mut accept_idx: Option<usize> = if ac_accept_key {
                    Some(tab.ac_selected_idx)
                } else {
                    None
                };

                let popup_pos = Pos2::new(px, py + 4.0);
                egui::Area::new(ui.make_persistent_id(("sql_ac_popup", tab.id)))
                    .order(egui::Order::Foreground)
                    .fixed_pos(popup_pos)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style())
                            .fill(pal.bg_panel)
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .inner_margin(egui::Margin::same(4))
                            .show(ui, |ui| {
                                ui.set_min_width(240.0);
                                for (idx, s) in suggestions.iter().enumerate() {
                                    let is_sel = idx == tab.ac_selected_idx;
                                    let kind_badge = match s.kind {
                                        "table" => RichText::new("TBL").small().color(pal.success),
                                        "col" => RichText::new("COL").small().color(pal.warning),
                                        _ => RichText::new("SQL").small().color(pal.accent),
                                    };
                                    let row_resp = ui.horizontal(|ui| {
                                        ui.label(kind_badge);
                                        ui.selectable_label(
                                            is_sel,
                                            RichText::new(&s.label).monospace().size(12.0),
                                        )
                                    });
                                    if row_resp.inner.clicked() {
                                        accept_idx = Some(idx);
                                    }
                                }
                                ui.separator();
                                ui.label(
                                    RichText::new("Tab / Click to insert • ↑↓ select • Esc close")
                                        .small()
                                        .color(pal.text_muted),
                                );
                            });
                    });

                if let Some(idx) = accept_idx {
                    if let Some(chosen) = suggestions.get(idx) {
                        let start_byte = byte_idx - prefix.len();
                        let mut new_sql =
                            String::with_capacity(tab.sql_text.len() + chosen.label.len() + 2);
                        new_sql.push_str(&tab.sql_text[..start_byte]);
                        new_sql.push_str(&chosen.label);
                        if !chosen.label.ends_with(' ') && !chosen.label.ends_with('(') {
                            new_sql.push(' ');
                        }
                        let new_cursor_chars = new_sql.chars().count();
                        new_sql.push_str(&tab.sql_text[byte_idx..]);
                        tab.sql_text = new_sql;
                        tab.dirty = true;
                        tab.ac_dismissed = true;
                        tab.last_cursor_idx = new_cursor_chars;
                        next_visible = false;

                        // Update TextEdit's internal cursor position & keep focus
                        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), editor_id) {
                            let ccursor = egui::text::CCursor::new(new_cursor_chars);
                            state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::one(ccursor)));
                            state.store(ui.ctx(), editor_id);
                        }
                        ui.ctx().memory_mut(|m| m.request_focus(editor_id));
                    }
                }
            }
        }
    }
    tab.ac_visible = next_visible;
}

fn render_query_history(
    ui: &mut egui::Ui,
    tab: &mut QueryTabState,
    history: &[QueryHistoryItem],
    pal: &Palette,
) {
    if history.is_empty() {
        ui.centered_and_justified(|ui| {
            ui.label(RichText::new("No query history yet.").color(pal.text_muted));
        });
        return;
    }

    egui::ScrollArea::vertical().show(ui, |ui| {
        for item in history {
            ui.horizontal(|ui| {
                let status = if item.success {
                    RichText::new("OK").small().strong().color(pal.success)
                } else {
                    RichText::new("ERR").small().strong().color(pal.danger)
                };
                ui.label(status);
                ui.label(
                    RichText::new(item.timestamp.format("%H:%M:%S").to_string())
                        .monospace()
                        .size(11.5)
                        .color(pal.text_muted),
                );
                ui.label(
                    RichText::new(format!("{}@{}", item.database, item.server_name))
                        .size(11.5)
                        .color(pal.accent),
                );
                let single_line = item.sql.replace('\n', " ");
                let preview = if single_line.len() > 90 {
                    format!("{}...", single_line.chars().take(90).collect::<String>())
                } else {
                    single_line
                };
                if ui
                    .selectable_label(false, RichText::new(preview).monospace())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    tab.sql_text = item.sql.clone();
                    tab.active_query_tab = QuerySubTab::Query;
                    tab.dirty = true;
                }
            });
            ui.separator();
        }
    });
}

fn highlight_sql(
    text: &str,
    font_size: f32,
    normal_color: Color32,
    keyword_color: Color32,
    comment_color: Color32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font = FontId::monospace(font_size);

    let string_color = Color32::from_rgb(22, 163, 74);
    let number_color = Color32::from_rgb(217, 119, 6);

    let keywords = [
        "SELECT", "FROM", "WHERE", "AND", "OR", "NOT", "IN", "IS", "NULL", "AS", "ON", "JOIN",
        "LEFT", "RIGHT", "INNER", "OUTER", "FULL", "CROSS", "GROUP", "BY", "ORDER", "ASC", "DESC",
        "LIMIT", "OFFSET", "HAVING", "DISTINCT", "COUNT", "SUM", "AVG", "MIN", "MAX", "INSERT",
        "INTO", "VALUES", "UPDATE", "SET", "DELETE", "CREATE", "TABLE", "ALTER", "DROP", "INDEX",
        "VIEW", "SCHEMA", "DATABASE", "PRIMARY", "KEY", "FOREIGN", "REFERENCES", "DEFAULT",
        "CASE", "WHEN", "THEN", "ELSE", "END", "UNION", "ALL", "EXISTS", "BETWEEN", "LIKE",
        "ILIKE", "TRUE", "FALSE", "RETURNING", "WITH", "EXPLAIN", "ANALYZE", "BEGIN", "COMMIT",
        "ROLLBACK",
    ];

    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        if i + 1 < len && bytes[i] == b'-' && bytes[i + 1] == b'-' {
            let start = i;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            job.append(
                &text[start..i],
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color: comment_color,
                    italics: true,
                    ..Default::default()
                },
            );
            continue;
        }

        if bytes[i] == b'\'' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\'' {
                    i += 1;
                    if i < len && bytes[i] == b'\'' {
                        i += 1;
                    } else {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            job.append(
                &text[start..i],
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color: string_color,
                    ..Default::default()
                },
            );
            continue;
        }

        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &text[start..i];
            let is_kw = keywords.contains(&word.to_ascii_uppercase().as_str());
            job.append(
                word,
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color: if is_kw { keyword_color } else { normal_color },
                    ..Default::default()
                },
            );
            continue;
        }

        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            job.append(
                &text[start..i],
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color: number_color,
                    ..Default::default()
                },
            );
            continue;
        }

        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        job.append(
            &text[i..i + ch_len],
            0.0,
            TextFormat {
                font_id: font.clone(),
                color: normal_color,
                ..Default::default()
            },
        );
        i += ch_len;
    }

    job
}
