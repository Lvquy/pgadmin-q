use crate::models::query::{CellValue, QueryResult, QueryTabState};
use crate::ui::icons::{icon_button, ToolbarIcon};
use crate::ui::theme::Palette;
use eframe::egui::{self, Color32, RichText, Stroke};
use egui_extras::{Column, TableBuilder};

pub enum DataGridAction {
    SaveChanges(egui::Id, uuid::Uuid),
}

pub fn render_data_output(
    ui: &mut egui::Ui,
    tab: &mut QueryTabState,
    pal: &Palette,
) -> Option<DataGridAction> {
    let mut action = None;

    let Some(res) = tab.result.clone() else {
        ui.centered_and_justified(|ui| {
            ui.label(
                RichText::new("No data output. Execute a query to get output.")
                    .color(pal.text_muted),
            );
        });
        return None;
    };

    if res.is_error {
        ui.colored_label(pal.danger, &res.message);
        return None;
    }

    if res.columns.is_empty() {
        ui.centered_and_justified(|ui| {
            ui.label(RichText::new(&res.message).color(pal.text_primary));
        });
        return None;
    }

    let has_pk = res.columns.iter().any(|c| c.is_primary_key);
    let is_editable = res.source_table.is_some() && has_pk;

    let total_rows = res.rows.len();
    let page_size = tab.page_size.max(1);
    let total_pages = total_rows.div_ceil(page_size).max(1);
    if tab.current_page > total_pages {
        tab.current_page = total_pages;
    }
    if tab.current_page == 0 {
        tab.current_page = 1;
    }

    let start_idx = (tab.current_page - 1) * page_size;
    let end_idx = (start_idx + page_size).min(total_rows);

    // Data Output Toolbar (pgAdmin 4 style with crisp icons)
    egui::Frame::NONE
        .fill(pal.bg_toolbar)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // Add Row (+)
                if icon_button(
                    ui,
                    ToolbarIcon::Plus,
                    res.source_table.is_some(),
                    pal.text_primary,
                    None,
                    if res.source_table.is_some() {
                        "Add new row (INSERT)"
                    } else {
                        "Read-only: table not detected"
                    },
                )
                .clicked()
                {
                    let blank = vec![None; res.columns.len()];
                    tab.pending_edits.inserted_rows.push(blank);
                    let new_idx = tab.pending_edits.inserted_rows.len() - 1;
                    tab.pending_edits.editing_cell = Some((true, new_idx, 0, String::new()));
                }

                // Delete Selected Row (Trash)
                let can_delete = is_editable && tab.pending_edits.selected_row.is_some();
                if icon_button(
                    ui,
                    ToolbarIcon::Trash,
                    can_delete,
                    pal.danger,
                    None,
                    if is_editable {
                        "Delete selected row (click # column to select row)"
                    } else {
                        "Requires Primary Key to delete rows"
                    },
                )
                .clicked()
                {
                    if let Some(r_idx) = tab.pending_edits.selected_row {
                        if tab.pending_edits.deleted_rows.contains(&r_idx) {
                            tab.pending_edits.deleted_rows.remove(&r_idx);
                        } else {
                            tab.pending_edits.deleted_rows.insert(r_idx);
                        }
                    }
                }

                // Save Data Changes (Floppy)
                let has_changes = tab.pending_edits.has_changes();
                let save_tint = if has_changes {
                    Color32::WHITE
                } else {
                    pal.text_muted
                };
                let save_fill = if has_changes { Some(pal.accent) } else { None };
                if icon_button(
                    ui,
                    ToolbarIcon::Save,
                    has_changes && !tab.pending_edits.saving,
                    save_tint,
                    save_fill,
                    "Save Data Changes (Execute UPDATE/INSERT/DELETE)",
                )
                .clicked()
                {
                    // Commit any currently open cell editor first
                    commit_active_editor(tab);
                    action = Some(DataGridAction::SaveChanges(ui.id(), tab.id));
                }

                if has_changes {
                    ui.label(
                        RichText::new(format!("{} pending", tab.pending_edits.change_count()))
                            .small()
                            .strong()
                            .color(pal.warning),
                    );
                    if ui.small_button("Discard").clicked() {
                        tab.pending_edits.clear();
                    }
                }

                ui.separator();

                if icon_button(
                    ui,
                    ToolbarIcon::Copy,
                    true,
                    pal.text_primary,
                    None,
                    "Copy All (TSV)",
                )
                .clicked()
                {
                    ui.ctx().copy_text(result_to_tsv(&res));
                }

                if icon_button(
                    ui,
                    ToolbarIcon::Download,
                    true,
                    pal.accent,
                    None,
                    "Export CSV",
                )
                .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("query_result.csv")
                        .add_filter("CSV", &["csv"])
                        .save_file()
                    {
                        let _ = export_csv(&res, &path);
                    }
                }
                if ui.small_button("JSON").on_hover_text("Export JSON").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("query_result.json")
                        .add_filter("JSON", &["json"])
                        .save_file()
                    {
                        let _ = export_json(&res, &path);
                    }
                }

                if !is_editable {
                    ui.separator();
                    ui.label(
                        RichText::new("Read-only")
                            .small()
                            .color(pal.text_muted),
                    )
                    .on_hover_text("Inline edit/delete requires a single-table SELECT with a Primary Key");
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(tab.current_page < total_pages, egui::Button::new(">|"))
                        .clicked()
                    {
                        tab.current_page = total_pages;
                    }
                    if ui
                        .add_enabled(tab.current_page < total_pages, egui::Button::new(">"))
                        .clicked()
                    {
                        tab.current_page += 1;
                    }
                    ui.label(format!("Page {} of {}", tab.current_page, total_pages));
                    if ui
                        .add_enabled(tab.current_page > 1, egui::Button::new("<"))
                        .clicked()
                    {
                        tab.current_page -= 1;
                    }
                    if ui
                        .add_enabled(tab.current_page > 1, egui::Button::new("|<"))
                        .clicked()
                    {
                        tab.current_page = 1;
                    }

                    ui.separator();
                    let showing_from = if total_rows == 0 { 0 } else { start_idx + 1 };
                    ui.label(
                        RichText::new(format!(
                            "Showing rows: {} to {} of {}{}",
                            showing_from,
                            end_idx,
                            total_rows,
                            if res.truncated { " (limited)" } else { "" }
                        ))
                        .size(12.0)
                        .color(pal.text_muted),
                    );
                });
            });
        });

    ui.add_space(4.0);

    // Virtualized Table with horizontal scroll
    egui::ScrollArea::horizontal()
        .id_salt(("data_grid_hscroll", tab.id))
        .show(ui, |ui| {
            let mut table = TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .column(Column::initial(48.0).at_least(36.0));

            for _ in &res.columns {
                table = table.column(Column::initial(145.0).at_least(75.0).resizable(true));
            }

            let inserted_count = tab.pending_edits.inserted_rows.len();
            let page_rows_len = end_idx - start_idx;
            let total_display_rows = page_rows_len + inserted_count;

            table
                .header(38.0, |mut header| {
                    header.col(|ui| {
                        ui.painter().rect_filled(ui.max_rect(), 0.0, pal.bg_header);
                        ui.label(RichText::new("#").strong().color(pal.text_muted));
                    });
                    for col in &res.columns {
                        header.col(|ui| {
                            let r = ui.max_rect();
                            ui.painter().rect_filled(r, 0.0, pal.bg_header);
                            ui.painter().line_segment(
                                [egui::pos2(r.right(), r.top()), egui::pos2(r.right(), r.bottom())],
                                Stroke::new(1.0_f32, pal.border),
                            );
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&col.name)
                                            .strong()
                                            .size(12.0)
                                            .color(pal.text_primary),
                                    );
                                    if col.is_primary_key {
                                        ui.label(
                                            RichText::new("[PK]")
                                                .strong()
                                                .size(10.5)
                                                .color(pal.accent),
                                        );
                                    }
                                });
                                ui.label(
                                    RichText::new(&col.type_name)
                                        .size(10.5)
                                        .color(pal.text_muted),
                                );
                            });
                        });
                    }
                })
                .body(|body| {
                    body.rows(24.0, total_display_rows, |mut row_ui| {
                        let local_idx = row_ui.index();
                        let is_inserted = local_idx >= page_rows_len;

                        if !is_inserted {
                            let global_idx = start_idx + local_idx;
                            let is_deleted = tab.pending_edits.deleted_rows.contains(&global_idx);
                            let is_selected = tab.pending_edits.selected_row == Some(global_idx);
                            let row_data = &res.rows[global_idx];

                            row_ui.col(|ui| {
                                let label_txt = if is_deleted {
                                    RichText::new(format!("DEL {}", global_idx + 1))
                                        .size(11.0)
                                        .strong()
                                        .color(pal.danger)
                                } else {
                                    RichText::new((global_idx + 1).to_string())
                                        .size(11.5)
                                        .color(if is_selected {
                                            pal.accent
                                        } else {
                                            pal.text_muted
                                        })
                                };
                                if ui.selectable_label(is_selected, label_txt).clicked() {
                                    tab.pending_edits.selected_row = Some(global_idx);
                                }
                            });

                            for (c_idx, orig_cell) in row_data.iter().enumerate() {
                                row_ui.col(|ui| {
                                    let is_editing = matches!(
                                        &tab.pending_edits.editing_cell,
                                        Some((false, r, c, _)) if *r == global_idx && *c == c_idx
                                    );

                                    if is_editing {
                                        if let Some((_, _, _, ref mut buf)) =
                                            tab.pending_edits.editing_cell
                                        {
                                            let resp = ui.add(
                                                egui::TextEdit::singleline(buf)
                                                    .desired_width(ui.available_width()),
                                            );
                                            resp.request_focus();
                                            let enter =
                                                ui.input(|i| i.key_pressed(egui::Key::Enter));
                                            let esc =
                                                ui.input(|i| i.key_pressed(egui::Key::Escape));
                                            if enter || resp.lost_focus() {
                                                let val = buf.clone();
                                                let mapped = if val.eq_ignore_ascii_case("[null]") {
                                                    None
                                                } else {
                                                    Some(val)
                                                };
                                                tab.pending_edits
                                                    .edited_cells
                                                    .insert((global_idx, c_idx), mapped);
                                                tab.pending_edits.editing_cell = None;
                                            } else if esc {
                                                tab.pending_edits.editing_cell = None;
                                            }
                                        }
                                        return;
                                    }

                                    let edited_opt = tab
                                        .pending_edits
                                        .edited_cells
                                        .get(&(global_idx, c_idx))
                                        .cloned();
                                    let is_edited = edited_opt.is_some();

                                    if is_edited || is_deleted {
                                        let bg = if is_deleted {
                                            Color32::from_rgba_unmultiplied(220, 38, 38, 28)
                                        } else {
                                            Color32::from_rgba_unmultiplied(217, 119, 6, 32)
                                        };
                                        ui.painter().rect_filled(ui.max_rect(), 0.0, bg);
                                    }

                                    let display_text = match &edited_opt {
                                        Some(Some(v)) => v.clone(),
                                        Some(None) => "[null]".to_string(),
                                        None => orig_cell.display_str().to_string(),
                                    };
                                    let is_null = match &edited_opt {
                                        Some(None) => true,
                                        Some(Some(_)) => false,
                                        None => matches!(orig_cell, CellValue::Null),
                                    };

                                    let text_widget = if is_null {
                                        RichText::new("[null]")
                                            .italics()
                                            .size(12.0)
                                            .color(Color32::from_rgb(148, 163, 184))
                                    } else {
                                        let preview = if display_text.len() > 100 {
                                            format!(
                                                "{}...",
                                                display_text.chars().take(100).collect::<String>()
                                            )
                                        } else {
                                            display_text.to_string()
                                        };
                                        let mut rt = RichText::new(preview).size(12.0).color(
                                            if is_deleted {
                                                pal.danger
                                            } else {
                                                pal.text_primary
                                            },
                                        );
                                        if is_deleted {
                                            rt = rt.strikethrough();
                                        } else if is_edited {
                                            rt = rt.strong();
                                        }
                                        rt
                                    };

                                    let resp = ui.add(
                                        egui::Label::new(text_widget).sense(egui::Sense::click()),
                                    );

                                    if is_editable && !is_deleted && resp.clicked() {
                                        tab.pending_edits.selected_row = Some(global_idx);
                                        let init_val = match edited_opt {
                                            Some(Some(v)) => v.clone(),
                                            Some(None) => String::new(),
                                            None => match orig_cell {
                                                CellValue::Null => String::new(),
                                                _ => orig_cell.display_str().to_string(),
                                            },
                                        };
                                        tab.pending_edits.editing_cell =
                                            Some((false, global_idx, c_idx, init_val));
                                    }

                                    resp.context_menu(|ui| {
                                        if ui.button("Copy Cell Value").clicked() {
                                            ui.ctx().copy_text(display_text.to_string());
                                            ui.close_menu();
                                        }
                                        if is_editable && !is_deleted {
                                            if ui.button("Set NULL").clicked() {
                                                tab.pending_edits
                                                    .edited_cells
                                                    .insert((global_idx, c_idx), None);
                                                ui.close_menu();
                                            }
                                            if is_edited && ui.button("Revert Cell").clicked() {
                                                tab.pending_edits
                                                    .edited_cells
                                                    .remove(&(global_idx, c_idx));
                                                ui.close_menu();
                                            }
                                        }
                                    });
                                });
                            }
                        } else {
                            // Newly Inserted Row
                            let ins_idx = local_idx - page_rows_len;
                            row_ui.col(|ui| {
                                ui.label(
                                    RichText::new(format!("NEW {}", ins_idx + 1))
                                        .small()
                                        .strong()
                                        .color(pal.success),
                                );
                            });

                            let col_count = res.columns.len();
                            for c_idx in 0..col_count {
                                row_ui.col(|ui| {
                                    ui.painter().rect_filled(
                                        ui.max_rect(),
                                        0.0,
                                        Color32::from_rgba_unmultiplied(22, 163, 74, 20),
                                    );
                                    let is_editing = matches!(
                                        &tab.pending_edits.editing_cell,
                                        Some((true, r, c, _)) if *r == ins_idx && *c == c_idx
                                    );

                                    if is_editing {
                                        if let Some((_, _, _, ref mut buf)) =
                                            tab.pending_edits.editing_cell
                                        {
                                            let resp = ui.add(
                                                egui::TextEdit::singleline(buf)
                                                    .desired_width(ui.available_width()),
                                            );
                                            resp.request_focus();
                                            let enter =
                                                ui.input(|i| i.key_pressed(egui::Key::Enter));
                                            let esc =
                                                ui.input(|i| i.key_pressed(egui::Key::Escape));
                                            if enter || resp.lost_focus() {
                                                let val = buf.clone();
                                                tab.pending_edits.inserted_rows[ins_idx][c_idx] =
                                                    if val.is_empty() { None } else { Some(val) };
                                                tab.pending_edits.editing_cell = None;
                                            } else if esc {
                                                tab.pending_edits.editing_cell = None;
                                            }
                                        }
                                        return;
                                    }

                                    let cur_val = tab.pending_edits.inserted_rows[ins_idx][c_idx]
                                        .as_deref()
                                        .unwrap_or("[default/null]");
                                    let resp = ui.add(
                                        egui::Label::new(
                                            RichText::new(cur_val).size(12.0).color(
                                                if tab.pending_edits.inserted_rows[ins_idx][c_idx]
                                                    .is_none()
                                                {
                                                    pal.text_muted
                                                } else {
                                                    pal.text_primary
                                                },
                                            ),
                                        )
                                        .sense(egui::Sense::click()),
                                    );
                                    if resp.clicked() {
                                        let init_val = tab.pending_edits.inserted_rows[ins_idx]
                                            [c_idx]
                                            .clone()
                                            .unwrap_or_default();
                                        tab.pending_edits.editing_cell =
                                            Some((true, ins_idx, c_idx, init_val));
                                    }
                                });
                            }
                        }
                    });
                });
        });

    action
}

fn commit_active_editor(tab: &mut QueryTabState) {
    if let Some((is_inserted, r_idx, c_idx, buf)) = tab.pending_edits.editing_cell.take() {
        let mapped = if buf.eq_ignore_ascii_case("[null]") || (is_inserted && buf.is_empty()) {
            None
        } else {
            Some(buf)
        };
        if is_inserted {
            if let Some(row) = tab.pending_edits.inserted_rows.get_mut(r_idx) {
                if c_idx < row.len() {
                    row[c_idx] = mapped;
                }
            }
        } else {
            tab.pending_edits.edited_cells.insert((r_idx, c_idx), mapped);
        }
    }
}

fn result_to_tsv(res: &QueryResult) -> String {
    let mut out = String::new();
    let headers: Vec<&str> = res.columns.iter().map(|c| c.name.as_str()).collect();
    out.push_str(&headers.join("\t"));
    out.push('\n');
    for row in &res.rows {
        let vals: Vec<&str> = row.iter().map(|c| c.display_str()).collect();
        out.push_str(&vals.join("\t"));
        out.push('\n');
    }
    out
}

fn export_csv(res: &QueryResult, path: &std::path::Path) -> Result<(), String> {
    let mut wtr = csv::Writer::from_path(path).map_err(|e| e.to_string())?;
    let headers: Vec<&str> = res.columns.iter().map(|c| c.name.as_str()).collect();
    wtr.write_record(&headers).map_err(|e| e.to_string())?;
    for row in &res.rows {
        let vals: Vec<&str> = row
            .iter()
            .map(|c| match c {
                CellValue::Null => "",
                _ => c.display_str(),
            })
            .collect();
        wtr.write_record(&vals).map_err(|e| e.to_string())?;
    }
    wtr.flush().map_err(|e| e.to_string())
}

fn export_json(res: &QueryResult, path: &std::path::Path) -> Result<(), String> {
    let mut json_rows = Vec::with_capacity(res.rows.len());
    for row in &res.rows {
        let mut map = serde_json::Map::new();
        for (col, cell) in res.columns.iter().zip(row.iter()) {
            let val = match cell {
                CellValue::Null => serde_json::Value::Null,
                CellValue::Bool(b) => serde_json::Value::Bool(*b),
                CellValue::Number(n) => {
                    if let Ok(i) = n.parse::<i64>() {
                        serde_json::Value::Number(i.into())
                    } else if let Ok(f) = n.parse::<f64>() {
                        serde_json::Number::from_f64(f)
                            .map(serde_json::Value::Number)
                            .unwrap_or_else(|| serde_json::Value::String(n.clone()))
                    } else {
                        serde_json::Value::String(n.clone())
                    }
                }
                CellValue::Text(s) => serde_json::Value::String(s.clone()),
            };
            map.insert(col.name.clone(), val);
        }
        json_rows.push(serde_json::Value::Object(map));
    }
    let json_str = serde_json::to_string_pretty(&json_rows).map_err(|e| e.to_string())?;
    std::fs::write(path, json_str).map_err(|e| e.to_string())
}
